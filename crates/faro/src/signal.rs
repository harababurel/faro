//! The real Signal backend from the command line (M7): `faro link`, `faro
//! ids`, `faro refresh-pictures` and opening the linked account for the TUI.
//! Runs before the TUI takes the terminal, so it prints to stdout.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::time::Duration;

use anyhow::Context as _;
use faro_core::backend::BackendEvents;
use faro_core::domain::ServiceId;
use faro_core::guard::Allowlist;
use faro_core::paths::Paths;
use faro_core::store::{ACCOUNT_ACI_KEY, Profile, Store};
use faro_presage::{LinkCheck, PresageBackend, TransferOutcome, TransferStage};

/// How long `faro link` waits for Signal to confirm whether an existing link
/// is still valid before refusing without `--relink`.
const LINK_CHECK_TIMEOUT: Duration = Duration::from_secs(10);

struct ExistingLink {
    aci: Option<ServiceId>,
    active_to_unlink: Option<faro_presage::Linked>,
}

/// Inspect an existing `presage.db`, if any, and decide whether linking may
/// proceed (auto-allowing when Signal already unlinked this device).
async fn inspect_existing_link(
    data_dir: &Path,
    target: &Path,
    relink: bool,
) -> anyhow::Result<ExistingLink> {
    if !tokio::fs::try_exists(target)
        .await
        .with_context(|| format!("checking {}", target.display()))?
    {
        return Ok(ExistingLink {
            aci: None,
            active_to_unlink: None,
        });
    }
    let existing_store = faro_presage::open_store(target)
        .await
        .with_context(|| format!("opening {}", target.display()))?;
    if !faro_presage::is_linked(&existing_store).await {
        existing_store.close().await;
        return Ok(ExistingLink {
            aci: None,
            active_to_unlink: None,
        });
    }
    let existing = faro_presage::load(existing_store)
        .await
        .with_context(|| format!("loading {}", target.display()))?;
    let aci = Some(ServiceId::Aci(existing.registration_data().service_ids.aci));
    if relink {
        say(&format!(
            "Replacing the Signal link in {} (your local history and config are kept).\n",
            data_dir.display()
        ));
        return Ok(ExistingLink {
            aci,
            active_to_unlink: Some(existing),
        });
    }
    say("Checking existing link with Signal…\n");
    match faro_presage::check_link(&existing, LINK_CHECK_TIMEOUT).await {
        LinkCheck::Unlinked => {
            existing.store().close().await;
            say(
                "Signal no longer recognises this device (it was unlinked). \
                 Linking again — your local history and config are kept.\n",
            );
            Ok(ExistingLink {
                aci,
                active_to_unlink: None,
            })
        }
        LinkCheck::Active => {
            existing.store().close().await;
            anyhow::bail!(
                "{} is already linked to a working Signal account. To replace \
                 this link, run `faro link --relink` (your local history and \
                 config are kept)",
                data_dir.display()
            );
        }
        LinkCheck::Offline(reason) => {
            existing.store().close().await;
            anyhow::bail!(
                "{} is already linked, and checking with Signal failed ({reason}). \
                 Run `faro link --relink` to replace it anyway (your local history \
                 and config are kept)",
                data_dir.display()
            );
        }
    }
}

/// Link this computer as a new device, showing the QR code to scan, and
/// import the link-time history archive if the phone sends one (M11, D164).
///
/// When `presage.db` is already linked, checks with Signal first: if Signal
/// already unlinked this device, re-linking proceeds automatically (staging
/// into a sibling DB and swapping only on success so `Ctrl+C` or errors leave
/// existing data untouched). Pass `relink = true` (`--relink`) to replace a
/// link that still works or can't be verified online.
pub async fn link(
    paths: &Paths,
    device_name: Option<String>,
    relink: bool,
    allowlist: Option<&Allowlist>,
) -> anyhow::Result<()> {
    let data_dir = paths.data_dir();
    let target = faro_presage::store_file(data_dir);
    let staging = faro_presage::staging_store_file(data_dir);
    faro_presage::remove_store_files(&staging).await;

    let faro_db_aci = Store::account_aci_of(&paths.db_file()).await.ok().flatten();
    let existing = inspect_existing_link(data_dir, &target, relink).await?;
    let expected_aci = existing.aci.or(faro_db_aci);
    let old_active = existing.active_to_unlink;
    let name = device_name.unwrap_or_else(|| {
        let host = gethostname::gethostname();
        faro_presage::default_device_name(host.to_str())
    });

    let staging_store = faro_presage::open_store(&staging)
        .await
        .with_context(|| format!("opening {}", staging.display()))?;
    let staging_handle = staging_store.clone();
    let linking = faro_presage::link(staging_store, name.clone(), |url| {
        let qr = qr_code(url.as_str(), qr_colors()).unwrap_or_default();
        say(&format!(
            "\nOn your phone, open Signal › Settings › Linked devices › Link new device, \
             and scan this code:\n\n{qr}\nThe device will be called \"{name}\". Waiting…\n"
        ));
    });
    let linked = tokio::select! {
        res = linking => match res {
            Ok(linked) => linked,
            Err(error) => {
                staging_handle.close().await;
                faro_presage::remove_store_files(&staging).await;
                if let Some(old) = old_active {
                    old.store().close().await;
                }
                return Err(error).context("linking failed");
            }
        },
        _ = tokio::signal::ctrl_c() => {
            staging_handle.close().await;
            faro_presage::remove_store_files(&staging).await;
            if let Some(old) = old_active {
                old.store().close().await;
            }
            say("\nCancelled linking. Existing data was not changed.\n");
            return Ok(());
        }
    };

    let aci = linked.registration_data().service_ids.aci;
    let new_me = ServiceId::Aci(aci);
    if let Some(expected) = expected_aci
        && expected != new_me
    {
        faro_presage::unlink_self_best_effort(&linked).await;
        linked.store().close().await;
        faro_presage::remove_store_files(&staging).await;
        if let Some(old) = old_active {
            old.store().close().await;
        }
        anyhow::bail!(
            "{} belongs to Signal account {expected}, but you scanned {new_me}. \
             The new link was cancelled and your existing data was not changed. \
             Use `--data-dir DIR` to link a different Signal account",
            data_dir.display()
        );
    }

    // `ephemeral_backup_key` is `#[serde(skip)]` in presage: capture it before
    // closing and swapping the staged database onto `presage.db`.
    let ephemeral_key = linked.registration_data().ephemeral_backup_key();
    linked.store().close().await;
    drop(linked);

    if let Some(old) = old_active {
        faro_presage::unlink_self_best_effort(&old).await;
        old.store().close().await;
    }

    faro_presage::swap_store_files(&staging, &target)
        .await
        .with_context(|| format!("replacing {}", target.display()))?;

    let store = faro_presage::open_store(&target)
        .await
        .with_context(|| format!("reopening {}", target.display()))?;
    let linked = faro_presage::load(store)
        .await
        .with_context(|| format!("reloading {}", target.display()))?;

    say(&format!("\nLinked. This account's Signal ID is {aci}.\n"));

    if let Some(ephemeral_key) = ephemeral_key {
        transfer_history(&linked, &ephemeral_key, new_me, paths, allowlist).await?;
    }

    // Record the owning ACI in `faro.db` so future re-links can still detect a
    // wrong-account scan even if `presage.db` was removed beforehand.
    if let Ok(faro_store) = Store::open(&paths.db_file(), Profile::Signal).await {
        let _ = faro_store
            .set_app_state(ACCOUNT_ACI_KEY, &new_me.to_string())
            .await;
        let _ = faro_store.close().await;
    }

    linked.store().close().await;
    say("Next: `faro ids --username <your username>` prints the IDs for an allowlist.\n");
    Ok(())
}

async fn transfer_history(
    linked: &faro_presage::Linked,
    ephemeral_key: &[u8; 32],
    me: ServiceId,
    paths: &Paths,
    allowlist: Option<&Allowlist>,
) -> anyhow::Result<()> {
    let fetching =
        faro_presage::fetch_transfer_archive(linked, ephemeral_key, |stage| match stage {
            TransferStage::WaitingForUpload => {
                say("Waiting for your phone to upload message history (press Ctrl+C to skip)…\n");
            }
            TransferStage::Downloading => {
                say("Downloading and decrypting message history…\n");
            }
        });
    let outcome = tokio::select! {
        res = fetching => res,
        _ = tokio::signal::ctrl_c() => {
            say("\nSkipped history transfer. The device remains linked.\n");
            return Ok(());
        }
    };
    match outcome {
        Ok(TransferOutcome::ContinueWithoutUpload) => {
            say("Continuing without transferring message history.\n");
        }
        Ok(TransferOutcome::RelinkRequested) => {
            let _ = faro_presage::clear_link(linked).await;
            anyhow::bail!(
                "the phone could not finish the history transfer in time and asked to link \
                 again; run `faro link` again"
            );
        }
        Ok(TransferOutcome::Transferred(history)) => {
            say("Importing transferred history…\n");
            let mut presage_store = linked.store().clone();
            history
                .save_to_presage_store(&mut presage_store, me)
                .await
                .context("saving transferred contacts and groups to presage's database")?;
            let db_file = paths.db_file();
            let faro_store = Store::open(&db_file, Profile::Signal)
                .await
                .with_context(|| format!("opening {}", db_file.display()))?;
            let summary = history
                .save_to_faro_store(&faro_store, &presage_store, me, allowlist)
                .await
                .context("importing transferred history into faro's database")?;
            faro_store
                .close()
                .await
                .context("closing faro's database")?;
            say(&format!(
                "Imported {} messages, {} contacts and {} groups.\n",
                summary.messages, summary.contacts, summary.groups
            ));
        }
        Err(error) => {
            tracing::warn!(%error, "history transfer failed; continuing with linked device");
            say(&format!(
                "History transfer failed ({error}); the device remains linked.\n"
            ));
        }
    }
    Ok(())
}

/// `faro refresh-pictures` (D160): forget the saved pictures, faro's and
/// presage's (with presage's copies of profiles, which hold each picture's
/// path), so the next start fetches them again.
pub async fn refresh_pictures(paths: &faro_core::paths::Paths) -> anyhow::Result<()> {
    let file = faro_presage::store_file(paths.data_dir());
    let pictures_dir = &paths.pictures_dir();
    let forgotten = faro_presage::forget_pictures(&file)
        .await
        .with_context(|| format!("clearing presage's pictures in {}", file.display()))?;
    let removed = crate::app::pictures::clear(pictures_dir)
        .await
        .with_context(|| format!("emptying {}", pictures_dir.display()))?;
    say(&format!(
        "Forgot {removed} saved pictures, and presage's {} profiles, {} profile pictures \
         and {} group pictures.\nThey're fetched again the next time faro starts (with \
         avatars = \"pictures\").\n",
        forgotten.profiles, forgotten.profile_pictures, forgotten.group_pictures
    ));
    Ok(())
}

/// Print the IDs an allowlist needs: this account's, those of the given
/// usernames, and the groups presage knows (titles and IDs, never members or
/// messages). Groups are learned from messages, so send one in the group
/// from the phone first; this catches up with queued messages before listing.
pub async fn ids(data_dir: &Path, usernames: &[String]) -> anyhow::Result<()> {
    let linked = load(data_dir).await?;
    let report = Box::pin(faro_presage::ids(linked, usernames))
        .await
        .context("looking up IDs")?;
    let mut out = format!("This account: {}\n", report.me);
    for (name, id) in &report.usernames {
        match id {
            Some(id) => writeln!(out, "Username {name}: {id}"),
            None => writeln!(out, "Username {name}: not found"),
        }?;
    }
    if report.groups.is_empty() {
        out.push_str(
            "No groups known yet. Send a message in the group from your phone, then run this again.\n",
        );
    }
    for (title, id) in &report.groups {
        writeln!(out, "Group \"{title}\": {id}")?;
    }
    out.push_str("\nAn allowlist file looks like this (keep only who faro may talk to):\n\n");
    let people: Vec<String> = report
        .usernames
        .iter()
        .filter_map(|(name, id)| id.map(|id| format!("  \"{id}\", # {name}")))
        .collect();
    let groups: Vec<String> = report
        .groups
        .iter()
        .map(|(title, id)| format!("  \"{id}\", # {title}"))
        .collect();
    writeln!(
        out,
        "people = [\n{}\n]\ngroups = [\n{}\n]",
        people.join("\n"),
        groups.join("\n")
    )?;
    say(&out);
    Ok(())
}

/// The linked account, or an error saying to run `faro link`.
pub async fn load(data_dir: &Path) -> anyhow::Result<faro_presage::Linked> {
    let file = faro_presage::store_file(data_dir);
    let store = faro_presage::open_store(&file)
        .await
        .with_context(|| format!("opening {}", file.display()))?;
    Ok(faro_presage::load(store).await?)
}

/// Start the backend on the linked account.
pub async fn start(
    data_dir: &Path,
    allowlist: Option<Allowlist>,
) -> anyhow::Result<(PresageBackend, BackendEvents)> {
    Ok(faro_presage::start(load(data_dir).await?, allowlist))
}

#[expect(
    clippy::print_stdout,
    reason = "`faro link` and `faro ids` talk on stdout before any TUI exists"
)]
fn say(text: &str) {
    print!("{text}");
    let _ = std::io::stdout().flush();
}

/// Exact black and white where the terminal shows RGB: themes may redefine
/// every palette entry (base16 themes make colour 16 orange), which phones
/// can't read. Elsewhere the basic ANSI black and bright white.
fn qr_colors() -> &'static str {
    use crate::theme::ColorDepth;
    match ColorDepth::detect(|name| std::env::var(name).ok()) {
        ColorDepth::Truecolor => "\x1b[38;2;255;255;255;48;2;0;0;0m",
        ColorDepth::Indexed256 | ColorDepth::Ansi16 => "\x1b[97;40m",
    }
}

/// A QR code drawn with half blocks, two modules per character cell, dark
/// on light (phones don't read inverted codes reliably), with the standard
/// 4-module quiet zone. `colors` sets light foreground and dark background.
fn qr_code(data: &str, colors: &str) -> Option<String> {
    const QUIET: usize = 4;
    let code = qrcode::QrCode::new(data.as_bytes()).ok()?;
    let width = code.width();
    let modules = code.to_colors();
    let dark = |x: usize, y: usize| -> bool {
        let (Some(x), Some(y)) = (x.checked_sub(QUIET), y.checked_sub(QUIET)) else {
            return false;
        };
        x < width && y < width && modules.get(y * width + x) == Some(&qrcode::Color::Dark)
    };
    let side = width + 2 * QUIET;
    let mut out = String::new();
    for y in (0..side).step_by(2) {
        out.push_str(colors);
        for x in 0..side {
            out.push(match (dark(x, y), dark(x, y + 1)) {
                (false, false) => '█',
                (true, false) => '▄',
                (false, true) => '▀',
                (true, true) => ' ',
            });
        }
        out.push_str("\x1b[0m\n");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_code_is_square_with_a_quiet_zone() {
        let colors = "\x1b[38;2;255;255;255;48;2;0;0;0m";
        let qr = qr_code("sgnl://linkdevice?uuid=abc&pub_key=def", colors).unwrap();
        let rows: Vec<&str> = qr.lines().collect();
        let cells = |row: &str| {
            row.trim_start_matches(colors)
                .trim_end_matches("\x1b[0m")
                .chars()
                .count()
        };
        let side = cells(rows[0]);
        assert_eq!(rows.len(), side.div_ceil(2));
        assert!(rows.iter().all(|r| cells(r) == side));
        // The quiet zone is light: full blocks in white.
        assert!(rows[0].contains(&"█".repeat(side)));
    }
}
