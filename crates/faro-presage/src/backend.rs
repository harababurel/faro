//! The [`Backend`] on a linked presage account, and the receive loop.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use faro_core::backend::{
    Account, Backend, BackendError, BackendEvent, BackendEvents, Capabilities, Capability,
    EVENT_CHANNEL_CAPACITY, IdentityUpdate, MessageRequestAction, OutgoingEdit, OutgoingMessage,
    ReactionChange, Result,
};
use faro_core::domain::{
    AttachmentRef, ConnectionState, Contact, ConversationId, DeliveryStatus, Direction, Group,
    GroupId, LinkedDevice, Message, MessageRef, PhoneNumber, ServiceId, Timestamp, TypingState,
    VerificationState,
};
use faro_core::guard::Allowlist;
use futures::StreamExt as _;
use presage::libsignal_service::ProfileManagerError;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::prelude::{MessageSenderError, ServiceError};
use presage::libsignal_service::protocol::{DeviceId, IdentityKeyStore as _, ProtocolAddress};
use presage::libsignal_service::session_store::SessionStoreExt as _;
use presage::libsignal_service::zkgroup::profiles::ProfileKey;
use presage::model::messages::Received;
use presage::proto::SyncMessage;
use presage::store::{ContentsStore as _, Store as _, Thread};
use presage_store_sqlite::SqliteStoreError;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::Linked;
use crate::convert::{self, MasterKey};
use crate::storage::{self, StoredContact};

/// Backoff between reconnection attempts: doubles from the first to the last.
const BACKOFF: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(60));
/// How long a profile fetch may take before a contact is shown without it.
const PROFILE_TIMEOUT: Duration = Duration::from_secs(5);
/// Longest wait for a picture (a profile fetch and a download, D160).
const PICTURE_TIMEOUT: Duration = Duration::from_secs(20);
/// Longest wait when pulling a group record listed in Signal's storage (D179).
const GROUP_TIMEOUT: Duration = Duration::from_secs(10);
/// Concurrent profile or group fetches over Signal's multiplexed WebSocket.
const FETCH_CONCURRENCY: usize = 4;
/// presage fetches a new sender's profile in the background; look again then.
const PROFILE_RECHECK: Duration = Duration::from_secs(5);
/// Longest wait for the contacts in Signal's storage service (D179).
const STORAGE_TIMEOUT: Duration = Duration::from_secs(30);

/// Snapshot of a group's known state so `announce_group` can emit system lines
/// when a newer revision renames the group, changes membership, or changes the
/// disappearing timer (D167).
#[derive(Clone)]
struct KnownGroup {
    key: MasterKey,
    revision: u32,
    title: String,
    members: Vec<ServiceId>,
    timer_secs: Option<u32>,
}

/// A linked Signal account. Cheap to clone: presage's manager shares its
/// connections and store.
#[derive(Clone)]
pub struct PresageBackend {
    manager: Linked,
    me: ServiceId,
    /// Optional `--allowlist` filter so background storage/profile/group syncs
    /// never fetch or store non-allowed groups or people (D62, D179).
    allowlist: Option<Allowlist>,
    /// Known state of each group seen, by faro's group ID.
    groups: Rc<RefCell<HashMap<GroupId, KnownGroup>>>,
    /// Last seen serialized identity key for each peer in this session (D163).
    identity_keys: Rc<RefCell<HashMap<ServiceId, Vec<u8>>>>,
    /// Known blocked conversations in this session (D176).
    blocked: Rc<RefCell<HashSet<ConversationId>>>,
    /// What Signal's storage service says about people, read once per run
    /// (D179).
    stored: Rc<RefCell<HashMap<ServiceId, StoredContact>>>,
    /// For contacts whose profile arrives later.
    events: mpsc::Sender<BackendEvent>,
}

/// Start receiving for a linked account. Must run inside a `LocalSet`.
pub fn start(manager: Linked, allowlist: Option<Allowlist>) -> (PresageBackend, BackendEvents) {
    let me = ServiceId::Aci(manager.registration_data().service_ids.aci);
    let (events, receiver) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
    let backend = PresageBackend {
        manager,
        me,
        allowlist,
        groups: Rc::default(),
        identity_keys: Rc::default(),
        blocked: Rc::default(),
        stored: Rc::default(),
        events: events.clone(),
    };
    tokio::task::spawn_local(receive(backend.clone(), events));
    (backend, receiver)
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "presage::Error is #[non_exhaustive]; anything else is a protocol error"
)]
pub(crate) fn backend_error(error: &presage::Error<SqliteStoreError>) -> BackendError {
    match error {
        presage::Error::ServiceError(service) => service_error(service),
        presage::Error::MessageSenderError(sender) => match sender.as_ref() {
            MessageSenderError::ServiceError(service) => service_error(service),
            _ => BackendError::Protocol(error.to_string()),
        },
        presage::Error::ProfileManagerError(ProfileManagerError::ServiceError(service)) => {
            service_error(service)
        }
        presage::Error::NotYetRegisteredError | presage::Error::RelinkNecessary => {
            BackendError::Unlinked
        }
        presage::Error::NotPrimaryDevice => BackendError::Protocol(
            "only the primary device (phone) can unlink other devices".into(),
        ),
        presage::Error::Store(store) => BackendError::Storage(store.to_string()),
        presage::Error::UnknownGroup | presage::Error::UnknownRecipient => BackendError::NotFound,
        presage::Error::Timeout(_)
        | presage::Error::IoError(_)
        | presage::Error::MessagePipeInterruptedError => BackendError::Network(error.to_string()),
        other => BackendError::Protocol(other.to_string()),
    }
}

/// Format a `presage::Error` for CLI output (e.g. `faro ids`, `faro link`),
/// surfacing WebSocket handshake status codes and unlinked/deprecated states.
pub(crate) fn format_presage_error(error: &presage::Error<SqliteStoreError>) -> String {
    match backend_error(error) {
        BackendError::Unlinked => BackendError::Unlinked.to_string(),
        BackendError::Deprecated => BackendError::Deprecated.to_string(),
        BackendError::Network(detail) => detail,
        BackendError::RateLimited { .. }
        | BackendError::Protocol(_)
        | BackendError::Storage(_)
        | BackendError::NotFound
        | BackendError::Unsupported(_)
        | BackendError::NotAllowed => error.to_string(),
    }
}

fn service_error(error: &ServiceError) -> BackendError {
    if matches!(error, ServiceError::Unauthorized) {
        BackendError::Unlinked
    } else if matches!(error, ServiceError::DeprecatedVersion) {
        BackendError::Deprecated
    } else if let ServiceError::RateLimitExceeded { retry_after, .. } = error {
        BackendError::RateLimited {
            retry_after: retry_after
                .and_then(|d| u64::try_from(d.num_seconds()).ok())
                .map(Duration::from_secs),
        }
    } else if let ServiceError::WsError(ws) = error {
        ws_error(ws)
    } else if matches!(
        error,
        ServiceError::Timeout { .. }
            | ServiceError::IO(_)
            | ServiceError::WsClosing { .. }
            | ServiceError::SendError { .. }
    ) {
        BackendError::Network(error.to_string())
    } else {
        BackendError::Protocol(error.to_string())
    }
}

/// Classify a `reqwest-websocket` error. `reqwest_websocket::Error`'s `Display`
/// hides its inner cause (e.g. `"websocket upgrade failed"` drops the HTTP
/// status code, and `"reqwest error"` drops DNS/TLS errors), so inspect the
/// typed handshake status and walk `std::error::Error::source()`.
fn ws_error(ws: &reqwest_websocket::Error) -> BackendError {
    if let reqwest_websocket::Error::Handshake(
        reqwest_websocket::HandshakeError::UnexpectedStatusCode(status),
    ) = ws
    {
        if *status == reqwest::StatusCode::UNAUTHORIZED {
            return BackendError::Unlinked;
        }
        if *status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return BackendError::RateLimited { retry_after: None };
        }
        if status.as_u16() == 499 {
            return BackendError::Deprecated;
        }
    }
    BackendError::Network(format_ws_error(ws))
}

/// Join `ws` and its `source()` chain so logs and notices show the real HTTP
/// status code or underlying transport error.
fn format_ws_error(ws: &reqwest_websocket::Error) -> String {
    let mut out = format!("Websocket error: {ws}");
    let mut current: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(ws);
    while let Some(source) = current {
        out.push_str(": ");
        out.push_str(&source.to_string());
        current = source.source();
    }
    out
}

impl PresageBackend {
    fn group_context(&self, group: GroupId) -> Result<presage::proto::GroupContextV2> {
        let (key, revision) = self
            .groups
            .borrow()
            .get(&group)
            .map(|g| (g.key, g.revision))
            .ok_or(BackendError::NotFound)?;
        Ok(convert::group_context(&key, revision))
    }

    /// Send any content to a conversation.
    async fn deliver(
        &self,
        to: ConversationId,
        content: impl Into<ContentBody>,
        sent_at: u64,
    ) -> Result<()> {
        let mut manager = self.manager.clone();
        let result = match to {
            ConversationId::Direct(peer) => {
                Box::pin(manager.send_message(convert::signal_id(peer), content, sent_at)).await
            }
            ConversationId::Group(group) => {
                let key = self
                    .groups
                    .borrow()
                    .get(&group)
                    .map(|g| g.key)
                    .ok_or(BackendError::NotFound)?;
                Box::pin(manager.send_message_to_group(&key, content, sent_at)).await
            }
        };
        result.map_err(|e| {
            tracing::warn!(error = %e, "sending failed");
            backend_error(&e)
        })?;
        match to {
            ConversationId::Direct(peer) if peer != self.me => {
                let _ = self.check_identity(peer, &self.events).await;
            }
            ConversationId::Direct(_) => {}
            ConversationId::Group(group) => {
                let key = self.groups.borrow().get(&group).map(|g| g.key);
                if let Some(key) = key
                    && let Ok(Some(g)) = self.manager.store().group(key).await
                {
                    for member in g.members {
                        let id = ServiceId::Aci(Uuid::from(member.aci));
                        if id != self.me {
                            let _ = self.check_identity(id, &self.events).await;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn group_of(&self, to: ConversationId) -> Result<Option<presage::proto::GroupContextV2>> {
        match to {
            ConversationId::Direct(_) => Ok(None),
            ConversationId::Group(group) => self.group_context(group).map(Some),
        }
    }

    /// A contact as faro sees it: the address-book name from the phone's
    /// contact sync, the profile name if presage has the profile.
    async fn contact(&self, id: ServiceId) -> Contact {
        let store = self.manager.store();
        let uuid = id.uuid();
        let synced = store
            .contact_by_id(&convert::signal_id(id))
            .await
            .ok()
            .flatten();
        let key = store
            .profile_key(&convert::signal_id(id))
            .await
            .ok()
            .flatten();
        let profile = match key {
            Some(key) => store.profile(uuid, key).await.ok().flatten(),
            None => None,
        };
        let stored = self.stored.borrow().get(&id).cloned().unwrap_or_default();
        Contact {
            service_id: id,
            name: stored.name.or_else(|| {
                synced
                    .as_ref()
                    .map(|c| c.name.clone())
                    .filter(|n| !n.trim().is_empty())
            }),
            profile_name: profile
                .and_then(|p| p.name)
                .map(|name| match name.family_name.filter(|f| !f.is_empty()) {
                    Some(family) => format!("{} {family}", name.given_name),
                    None => name.given_name,
                })
                .filter(|n| !n.trim().is_empty())
                .or(stored.profile_name),
            phone: synced
                .and_then(|c| c.phone_number)
                .map(|p| {
                    p.format()
                        .mode(presage::libsignal_service::prelude::phonenumber::Mode::E164)
                        .to_string()
                })
                .or(stored.phone)
                .map(PhoneNumber::new),
        }
    }

    fn allows_group(&self, id: GroupId) -> bool {
        self.allowlist
            .as_ref()
            .is_none_or(|list| list.groups.contains(&id))
    }

    fn allows_person(&self, id: ServiceId) -> bool {
        self.allowlist.as_ref().is_none_or(|list| {
            list.people.contains(&id)
                || self
                    .groups
                    .borrow()
                    .iter()
                    .any(|(gid, g)| list.groups.contains(gid) && g.members.contains(&id))
        })
    }

    /// Read names and profile keys from Signal's storage service, in the
    /// background, then fetch the profiles that were missing a key and
    /// announce everyone (D179).
    fn sync_stored_contacts(&self) {
        let backend = self.clone();
        tokio::task::spawn_local(async move {
            let read = storage::read(&backend.manager);
            let stored = match Box::pin(tokio::time::timeout(STORAGE_TIMEOUT, read)).await {
                Ok(Ok(stored)) => stored,
                Ok(Err(error)) => {
                    tracing::warn!(%error, "reading contacts from Signal's storage failed");
                    return;
                }
                Err(_) => {
                    tracing::warn!("reading contacts from Signal's storage timed out");
                    return;
                }
            };
            tracing::info!(
                contacts = stored.contacts.len(),
                groups = stored.groups.len(),
                "read contacts from Signal's storage"
            );
            *backend.stored.borrow_mut() = stored.contacts.into_iter().collect();
            // Groups first so `self.groups` (and the allowlist guard) knows
            // every allowed group's members before contacts are saved or
            // announced.
            let Some(mut ids) = backend.fetch_stored_groups(stored.groups).await else {
                return;
            };
            backend.keep_stored_contacts().await;
            let known = backend.known_people().await;
            ids.extend(
                known
                    .into_iter()
                    .filter(|id| backend.stored.borrow().contains_key(id)),
            );
            ids.retain(|&id| id != backend.me && backend.allows_person(id));
            ids.sort();
            ids.dedup();
            backend.announce_members(ids);
        });
    }

    /// Fetch the groups the storage service lists that faro hasn't seen a
    /// message in, and announce them (D179). `None` once the app is gone,
    /// otherwise the members of every newly added group.
    async fn fetch_stored_groups(&self, keys: Vec<MasterKey>) -> Option<Vec<ServiceId>> {
        let pending: Vec<MasterKey> = keys
            .into_iter()
            .filter(|key| {
                let id = convert::group_id(key);
                !self.groups.borrow().contains_key(&id) && self.allows_group(id)
            })
            .collect();
        futures::stream::iter(pending.iter().copied())
            .for_each_concurrent(FETCH_CONCURRENCY, |key| {
                let mut manager = self.manager.clone();
                async move {
                    // presage fetches and stores a group it doesn't have on the
                    // way to its picture; there's no call for the group alone.
                    let context = presage::proto::GroupContextV2 {
                        master_key: Some(key.to_vec()),
                        revision: Some(0),
                        ..Default::default()
                    };
                    let fetch = Box::pin(manager.retrieve_group_avatar(context));
                    match tokio::time::timeout(GROUP_TIMEOUT, fetch).await {
                        Ok(Ok(_)) => {}
                        Ok(Err(error)) => tracing::debug!(%error, "fetching a group failed"),
                        Err(_) => tracing::debug!("fetching a group timed out"),
                    }
                }
            })
            .await;
        let mut added = 0_usize;
        let mut members = Vec::new();
        for key in pending {
            let id = convert::group_id(&key);
            // Announces nothing if the group still isn't in the store (we
            // left it, or the fetch failed).
            if !announce_group(self, &self.events, key, 0, self.me, now_millis(), false).await {
                return None;
            }
            if let Some(group) = self.groups.borrow().get(&id) {
                added += 1;
                members.extend(group.members.iter().copied());
            }
        }
        tracing::info!(added, "groups from Signal's storage are up to date");
        Some(members)
    }

    /// Synced contacts and group members, without this account.
    async fn known_people(&self) -> Vec<ServiceId> {
        let mut ids: Vec<ServiceId> = match self.manager.store().contacts().await {
            Ok(synced) => synced
                .filter_map(std::result::Result::ok)
                .map(|c| ServiceId::Aci(c.uuid))
                .collect(),
            Err(_) => Vec::new(),
        };
        for (gid, group) in self.groups.borrow().iter() {
            if self.allows_group(*gid) {
                ids.extend(group.members.iter().copied());
            }
        }
        ids.sort();
        ids.dedup();
        ids.retain(|id| *id != self.me && self.allows_person(*id));
        ids
    }

    /// Write what the storage service said into presage's store, so names
    /// and profile keys are there at the next start, before the network.
    /// Again after each contact sync from the phone, which overwrites names.
    async fn keep_stored_contacts(&self) {
        let stored = self.stored.borrow().clone();
        let mut store = self.manager.store().clone();
        let seed_missing = store.contacts().await.is_ok_and(|mut c| c.next().is_none());
        for (id, person) in stored {
            let ServiceId::Aci(uuid) = id else { continue };
            if id == self.me || !self.allows_person(id) {
                continue;
            }
            if let Some(key) = person.profile_key {
                self.save_profile_key(uuid, ProfileKey::create(key)).await;
            }
            let known = store
                .contact_by_id(&convert::signal_id(id))
                .await
                .ok()
                .flatten();
            match known {
                Some(mut contact) => {
                    if let Some(name) = person.name
                        && contact.name != name
                    {
                        contact.name = name;
                        if let Err(error) = store.save_contact(&contact).await {
                            tracing::debug!(%error, "saving a contact from Signal's storage failed");
                        }
                    }
                }
                // Fresh link where the phone has no legacy contact rows yet:
                // seed active 1:1 contacts so they appear without waiting for
                // them to message first.
                None if seed_missing
                    && person.active
                    && self
                        .allowlist
                        .as_ref()
                        .is_none_or(|list| list.people.contains(&id)) =>
                {
                    let phone_number = person.phone.as_deref().and_then(|p| p.parse().ok());
                    let contact = presage::model::contacts::Contact {
                        uuid,
                        phone_number,
                        name: person.name.unwrap_or_default(),
                        verified: presage::libsignal_service::proto::Verified::default(),
                        profile_key: person.profile_key.map_or_else(Vec::new, |k| k.to_vec()),
                        expire_timer: 0,
                        expire_timer_version: 1,
                        inbox_position: 0,
                        avatar: None,
                    };
                    if let Err(error) = store.save_contact(&contact).await {
                        tracing::debug!(%error, "seeding a contact from Signal's storage failed");
                    }
                }
                None => {}
            }
        }
    }

    /// Fetch a profile from Signal's servers if presage doesn't have it yet.
    /// `true` if one was fetched.
    async fn fetch_profile(&self, id: ServiceId) -> bool {
        let ServiceId::Aci(uuid) = id else {
            return false;
        };
        let store = self.manager.store();
        let Ok(Some(key)) = store.profile_key(&convert::signal_id(id)).await else {
            return false;
        };
        if matches!(store.profile(uuid, key).await, Ok(Some(_))) {
            return false;
        }
        let mut manager = self.manager.clone();
        let fetch = manager
            .retrieve_profile_by_uuid(presage::libsignal_service::protocol::Aci::from(uuid), key);
        match Box::pin(tokio::time::timeout(PROFILE_TIMEOUT, fetch)).await {
            Ok(Ok(_)) => true,
            Ok(Err(error)) => {
                tracing::debug!(%error, "fetching a profile failed");
                false
            }
            Err(_) => {
                tracing::debug!("fetching a profile timed out");
                false
            }
        }
    }

    /// Fetch missing profiles in the background and announce the contacts
    /// that got one, so startup never waits for the network.
    /// Ask the phone to send its contacts, as Signal's desktop apps do once
    /// linked; they arrive later as `Received::Contacts`. In the
    /// background, so receiving never waits on it.
    fn request_contacts(&self) {
        let backend = self.clone();
        let mut manager = self.manager.clone();
        tokio::task::spawn_local(async move {
            match Box::pin(manager.request_contacts()).await {
                Ok(()) => tracing::info!("asked the phone for its contacts"),
                Err(error) => tracing::warn!(%error, "asking the phone for its contacts failed"),
            }
            let mut sync = convert::request_blocked_sync();
            sync.padding = SyncMessage::with_padding(&mut rand::rng()).padding;
            if let Err(error) = backend
                .deliver(ConversationId::Direct(backend.me), sync, now_millis())
                .await
            {
                tracing::debug!(%error, "asking the phone for its blocklist failed");
            }
        });
    }

    fn refresh_profiles(&self, ids: Vec<ServiceId>) {
        let allowed: Vec<ServiceId> = ids
            .into_iter()
            .filter(|&id| id != self.me && self.allows_person(id))
            .collect();
        if allowed.is_empty() {
            return;
        }
        let backend = self.clone();
        tokio::task::spawn_local(async move {
            let mut stream = futures::stream::iter(allowed)
                .map(|id| {
                    let backend = backend.clone();
                    async move {
                        if backend.fetch_profile(id).await {
                            Some(backend.contact(id).await)
                        } else {
                            None
                        }
                    }
                })
                .buffered(FETCH_CONCURRENCY);
            while let Some(maybe_contact) = stream.next().await {
                if let Some(contact) = maybe_contact
                    && backend
                        .events
                        .send(BackendEvent::ContactUpdated(contact))
                        .await
                        .is_err()
                {
                    return;
                }
            }
        });
    }

    /// Announce people who joined a group while faro runs (or were synced from
    /// Signal's storage), fetching missing profiles concurrently in the
    /// background.
    fn announce_members(&self, ids: Vec<ServiceId>) {
        let allowed: Vec<ServiceId> = ids
            .into_iter()
            .filter(|&id| id != self.me && self.allows_person(id))
            .collect();
        if allowed.is_empty() {
            return;
        }
        let backend = self.clone();
        tokio::task::spawn_local(async move {
            let people = allowed.len();
            let mut fetched = 0_usize;
            let mut stream = futures::stream::iter(allowed)
                .map(|id| {
                    let backend = backend.clone();
                    async move {
                        let did_fetch = backend.fetch_profile(id).await;
                        let contact = backend.contact(id).await;
                        (did_fetch, contact)
                    }
                })
                .buffered(FETCH_CONCURRENCY);
            while let Some((did_fetch, contact)) = stream.next().await {
                if did_fetch {
                    fetched += 1;
                }
                if backend
                    .events
                    .send(BackendEvent::ContactUpdated(contact))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            tracing::info!(people, fetched, "profiles are up to date");
        });
    }

    async fn groups_from_store(&self) -> Result<Vec<Group>> {
        let groups = self
            .manager
            .store()
            .groups()
            .await
            .map_err(|e| BackendError::Storage(e.to_string()))?;
        let mut found = Vec::new();
        for entry in groups {
            let Ok((key, group)) = entry else { continue };
            let id = convert::group_id(&key);
            let members: Vec<ServiceId> = group
                .members
                .iter()
                .map(|m| ServiceId::Aci(Uuid::from(m.aci)))
                .collect();
            let timer_secs = group
                .disappearing_messages_timer
                .and_then(|t| (t.duration > 0).then_some(t.duration));
            self.groups.borrow_mut().insert(
                id,
                KnownGroup {
                    key,
                    revision: group.revision,
                    title: group.title.clone(),
                    members: members.clone(),
                    timer_secs,
                },
            );
            for member in &group.members {
                self.save_profile_key(Uuid::from(member.aci), member.profile_key)
                    .await;
            }
            found.push(Group {
                id,
                title: group.title,
                members,
            });
        }
        Ok(found)
    }

    /// Remember someone's profile key (a group's member list has every
    /// member's), so their profile name can be fetched. presage itself only
    /// learns keys from the phone's contact sync and from messages (D64).
    async fn save_profile_key(&self, uuid: Uuid, key: ProfileKey) {
        if ServiceId::Aci(uuid) == self.me {
            return;
        }
        let mut store = self.manager.store().clone();
        let known = store
            .profile_key(&convert::signal_id(ServiceId::Aci(uuid)))
            .await
            .ok()
            .flatten();
        if known.is_some_and(|k| k.bytes == key.bytes) {
            return;
        }
        if let Err(error) = store.upsert_profile_key(&uuid, key).await {
            tracing::debug!(%error, "saving a profile key failed");
        }
    }

    async fn peer_identity_key(&self, id: ServiceId) -> Option<Vec<u8>> {
        let device_id = DeviceId::try_from(1u32).ok()?;
        let addr = ProtocolAddress::new(convert::signal_id(id).service_id_string(), device_id);
        let protocol_store = self.manager.store().aci_protocol_store();
        protocol_store
            .get_identity(&addr)
            .await
            .ok()
            .flatten()
            .map(|key| key.serialize().to_vec())
    }

    /// Compute the 60-digit safety number and phone-synced verification state
    /// for `id`, if presage has an identity key for them (D163).
    async fn identity_update(&self, id: ServiceId) -> Option<IdentityUpdate> {
        if id == self.me {
            return None;
        }
        let key_bytes = self.peer_identity_key(id).await?;
        let local = convert::signal_id(self.me);
        let peer = convert::signal_id(id);
        let safety_number = self
            .manager
            .store()
            .aci_protocol_store()
            .compute_safety_number(&local, &peer)
            .await
            .ok()?;
        self.identity_keys
            .borrow_mut()
            .insert(id, key_bytes.clone());
        let verified = self
            .manager
            .store()
            .contact_by_id(&peer)
            .await
            .ok()
            .flatten()
            .and_then(|c| {
                let stored_key = c.verified.identity_key.as_deref().unwrap_or(&[]);
                if stored_key.is_empty() || stored_key == key_bytes {
                    Some(convert::verification_state(c.verified.state()))
                } else {
                    None
                }
            });
        Some(IdentityUpdate {
            service_id: id,
            safety_number,
            verified,
        })
    }

    /// Check whether `id`'s identity key in presage's store is new or changed
    /// since we last observed it in this session, and emit `IdentityUpdated`
    /// if so. Returns `false` only if the event channel closed.
    async fn check_identity(&self, id: ServiceId, events: &mpsc::Sender<BackendEvent>) -> bool {
        if id == self.me {
            return true;
        }
        let Some(key_bytes) = self.peer_identity_key(id).await else {
            return true;
        };
        let unchanged = self
            .identity_keys
            .borrow()
            .get(&id)
            .is_some_and(|prev| *prev == key_bytes);
        if unchanged {
            return true;
        }
        let Some(update) = self.identity_update(id).await else {
            return true;
        };
        events
            .send(BackendEvent::IdentityUpdated(update))
            .await
            .is_ok()
    }

    async fn purge_thread(&self, conversation: ConversationId) {
        let mut store = self.manager.store().clone();
        let thread = match conversation {
            ConversationId::Direct(peer) => Thread::Contact(convert::signal_id(peer)),
            ConversationId::Group(group) => {
                let Some(key) = self.groups.borrow().get(&group).map(|g| g.key) else {
                    return;
                };
                Thread::Group(key)
            }
        };
        let Ok(contents) = store.messages(&thread, ..).await else {
            return;
        };
        let timestamps: Vec<u64> = contents
            .filter_map(std::result::Result::ok)
            .filter_map(|c| u64::try_from(c.metadata.client_timestamp.timestamp_millis()).ok())
            .collect();
        for ts in timestamps {
            let _ = store.delete_message(&thread, ts).await;
        }
    }
}

impl Backend for PresageBackend {
    fn capabilities(&self) -> Capabilities {
        Capabilities::NONE
            .with(Capability::Edit)
            .with(Capability::DeleteForEveryone)
            .with(Capability::Attachments)
            .with(Capability::Pictures)
    }

    fn whoami(&self) -> impl Future<Output = Result<Account>> {
        let data = self.manager.registration_data();
        std::future::ready(Ok(Account {
            service_id: self.me,
            phone: Some(PhoneNumber::new(
                data.phone_number
                    .format()
                    .mode(presage::libsignal_service::prelude::phonenumber::Mode::E164)
                    .to_string(),
            )),
        }))
    }

    async fn devices(&self) -> Result<Vec<LinkedDevice>> {
        let infos = Box::pin(self.manager.devices()).await.map_err(|e| {
            tracing::warn!(error = %e, "fetching linked devices failed");
            backend_error(&e)
        })?;
        let current_id = u32::from(self.manager.device_id());
        let local_name = self
            .manager
            .registration_data()
            .device_name()
            .map(str::to_owned);
        let mut devices: Vec<LinkedDevice> = infos
            .into_iter()
            .map(|info| {
                let id = u32::from(info.id);
                let is_current = id == current_id;
                let name = info
                    .name
                    .filter(|n| !n.trim().is_empty())
                    .or_else(|| is_current.then(|| local_name.clone()).flatten());
                let created_at = Timestamp::from_millis(
                    u64::try_from(info.created_at.timestamp_millis()).unwrap_or(0),
                );
                let last_seen = Timestamp::from_millis(
                    u64::try_from(info.last_seen.timestamp_millis()).unwrap_or(0),
                );
                LinkedDevice {
                    id,
                    name,
                    created_at,
                    last_seen,
                    is_current,
                }
            })
            .collect();
        devices.sort_by_key(|d| (!d.is_current, d.id != 1, d.id));
        Ok(devices)
    }

    async fn unlink_device(&self, device_id: u32) -> Result<()> {
        let current_id = u32::from(self.manager.device_id());
        if device_id == current_id {
            Box::pin(self.manager.unlink_self()).await.map_err(|e| {
                tracing::warn!(error = %e, "unlinking this device failed");
                backend_error(&e)
            })?;
            let _ = crate::clear_link(&self.manager).await;
            let _ = self
                .events
                .send(BackendEvent::Connection(ConnectionState::Unlinked))
                .await;
            Ok(())
        } else {
            Box::pin(self.manager.unlink_secondary(device_id))
                .await
                .map_err(|e| {
                    tracing::warn!(device_id, error = %e, "unlinking device failed");
                    backend_error(&e)
                })
        }
    }

    /// Contacts synced from the phone and the members of every group.
    async fn contacts(&self) -> Result<Vec<Contact>> {
        let synced = self
            .manager
            .store()
            .contacts()
            .await
            .map_err(|e| BackendError::Storage(e.to_string()))?;
        let mut ids: Vec<ServiceId> = synced
            .filter_map(std::result::Result::ok)
            .map(|c| ServiceId::Aci(c.uuid))
            .collect();
        for group in self.groups_from_store().await? {
            ids.extend(group.members);
        }
        ids.sort();
        ids.dedup();
        ids.retain(|id| *id != self.me);
        let mut contacts = Vec::with_capacity(ids.len());
        for id in &ids {
            contacts.push(self.contact(*id).await);
        }
        self.refresh_profiles(ids);
        Ok(contacts)
    }

    async fn groups(&self) -> Result<Vec<Group>> {
        self.groups_from_store().await
    }

    async fn identities(&self) -> Result<Vec<IdentityUpdate>> {
        let synced = self
            .manager
            .store()
            .contacts()
            .await
            .map_err(|e| BackendError::Storage(e.to_string()))?;
        let mut ids: Vec<ServiceId> = synced
            .filter_map(std::result::Result::ok)
            .map(|c| ServiceId::Aci(c.uuid))
            .collect();
        for group in self.groups_from_store().await? {
            ids.extend(group.members);
        }
        ids.sort();
        ids.dedup();
        ids.retain(|id| *id != self.me);
        let mut updates = Vec::new();
        for id in ids {
            if let Some(update) = self.identity_update(id).await {
                updates.push(update);
            }
        }
        Ok(updates)
    }

    async fn set_verification(&self, peer: ServiceId, verified: VerificationState) -> Result<()> {
        let Some(identity_key) = self.peer_identity_key(peer).await else {
            return Err(BackendError::NotFound);
        };
        let mut store = self.manager.store().clone();
        if let Ok(Some(mut contact)) = store.contact_by_id(&convert::signal_id(peer)).await {
            contact
                .verified
                .set_state(convert::proto_verification_state(verified));
            contact.verified.identity_key = Some(identity_key.clone());
            if let Err(error) = store.save_contact(&contact).await {
                tracing::warn!(%error, "saving contact verification failed");
            }
        }
        if let Some(mut sync) = convert::verified_sync_message(peer, identity_key, verified) {
            sync.padding = SyncMessage::with_padding(&mut rand::rng()).padding;
            self.deliver(ConversationId::Direct(self.me), sync, now_millis())
                .await?;
        }
        Ok(())
    }

    async fn disappearing_timers(&self) -> Result<Vec<(ConversationId, u32)>> {
        let mut timers = Vec::new();
        let contacts = self
            .manager
            .store()
            .contacts()
            .await
            .map_err(|e| BackendError::Storage(e.to_string()))?;
        for contact in contacts.filter_map(std::result::Result::ok) {
            if contact.expire_timer > 0 {
                timers.push((
                    ConversationId::Direct(ServiceId::Aci(contact.uuid)),
                    contact.expire_timer,
                ));
            }
        }
        let groups = self
            .manager
            .store()
            .groups()
            .await
            .map_err(|e| BackendError::Storage(e.to_string()))?;
        for (key, group) in groups.filter_map(std::result::Result::ok) {
            if let Some(timer) = group.disappearing_messages_timer
                && timer.duration > 0
            {
                timers.push((
                    ConversationId::Group(convert::group_id(&key)),
                    timer.duration,
                ));
            }
        }
        Ok(timers)
    }

    async fn set_disappearing_timer(
        &self,
        conversation: ConversationId,
        seconds: Option<u32>,
    ) -> Result<()> {
        let ConversationId::Direct(peer) = conversation else {
            return Err(BackendError::Unsupported(Capability::Edit));
        };
        let ServiceId::Aci(uuid) = peer else {
            return Err(BackendError::NotFound);
        };
        let mut store = self.manager.store().clone();
        if matches!(
            store.contact_by_id(&convert::signal_id(peer)).await,
            Ok(None)
        ) {
            let contact = presage::model::contacts::Contact {
                uuid,
                phone_number: None,
                name: String::new(),
                verified: presage::libsignal_service::proto::Verified::default(),
                profile_key: Vec::new(),
                expire_timer: 0,
                expire_timer_version: 1,
                inbox_position: 0,
                avatar: None,
            };
            let _ = store.save_contact(&contact).await;
        }
        let now = now_millis();
        let message = convert::timer_update(seconds, now, None);
        self.deliver(conversation, message, now).await
    }

    async fn respond_message_request(
        &self,
        conversation: ConversationId,
        action: MessageRequestAction,
    ) -> Result<()> {
        match action {
            MessageRequestAction::Block
            | MessageRequestAction::BlockAndDelete
            | MessageRequestAction::BlockAndSpam => {
                self.blocked.borrow_mut().insert(conversation);
            }
            MessageRequestAction::Accept | MessageRequestAction::Unblock => {
                self.blocked.borrow_mut().remove(&conversation);
            }
            MessageRequestAction::Delete | MessageRequestAction::Spam => {}
        }
        if matches!(
            action,
            MessageRequestAction::Delete
                | MessageRequestAction::BlockAndDelete
                | MessageRequestAction::Spam
                | MessageRequestAction::BlockAndSpam
        ) {
            self.purge_thread(conversation).await;
        }
        let mut outcome = Ok(());
        if let Some(mut sync) = convert::message_request_response_sync(conversation, action) {
            sync.padding = SyncMessage::with_padding(&mut rand::rng()).padding;
            let sent = self
                .deliver(ConversationId::Direct(self.me), sync, now_millis())
                .await;
            outcome = outcome.and(sent);
        }
        if matches!(
            action,
            MessageRequestAction::Block
                | MessageRequestAction::BlockAndDelete
                | MessageRequestAction::BlockAndSpam
                | MessageRequestAction::Unblock
        ) {
            let list: Vec<ConversationId> = self.blocked.borrow().iter().copied().collect();
            let mut sync = convert::blocked_sync_message(&list);
            sync.padding = SyncMessage::with_padding(&mut rand::rng()).padding;
            let sent = self
                .deliver(ConversationId::Direct(self.me), sync, now_millis())
                .await;
            outcome = outcome.and(sent);
        }
        outcome
    }

    async fn purge_expired(&self, messages: &[(ConversationId, MessageRef)]) -> Result<()> {
        let mut store = self.manager.store().clone();
        for &(conversation, msg_ref) in messages {
            let thread = match conversation {
                ConversationId::Direct(peer) => Thread::Contact(convert::signal_id(peer)),
                ConversationId::Group(group) => {
                    let Some(key) = self.groups.borrow().get(&group).map(|g| g.key) else {
                        continue;
                    };
                    Thread::Group(key)
                }
            };
            if let Err(error) = store
                .delete_message(&thread, msg_ref.sent_at.as_millis())
                .await
            {
                tracing::debug!(%error, "deleting expired message from presage store failed");
            }
        }
        Ok(())
    }

    /// What presage kept in these conversations' threads (it saves every
    /// message it receives or sends), oldest first.
    async fn stored_events(&self, conversations: &[ConversationId]) -> Result<Vec<BackendEvent>> {
        let store = self.manager.store();
        let mut events = Vec::new();
        for &conversation in conversations {
            let thread = match conversation {
                ConversationId::Direct(peer) => Thread::Contact(convert::signal_id(peer)),
                ConversationId::Group(group) => {
                    let Some(key) = self.groups.borrow().get(&group).map(|g| g.key) else {
                        continue;
                    };
                    Thread::Group(key)
                }
            };
            let contents = store
                .messages(&thread, ..)
                .await
                .map_err(|e| BackendError::Storage(e.to_string()))?;
            let mut contents: Vec<_> = contents.filter_map(std::result::Result::ok).collect();
            // presage lists the newest first.
            contents.reverse();
            for content in &contents {
                events.extend(convert::stored(content, self.me));
            }
        }
        Ok(events)
    }

    async fn send(&self, to: ConversationId, msg: OutgoingMessage) -> Result<()> {
        let group = self.group_of(to)?;
        let long_text = (msg.body.expose().len() > faro_core::domain::LONG_TEXT_THRESHOLD)
            .then(|| msg.body.expose().as_bytes().to_vec());
        let pointers = if msg.attachments.is_empty() && long_text.is_none() {
            Vec::new()
        } else {
            let mut specs =
                Vec::with_capacity(msg.attachments.len() + usize::from(long_text.is_some()));
            if let Some(bytes) = long_text {
                specs.push((convert::long_text_spec(bytes.len()), bytes));
            }
            for att in &msg.attachments {
                let path = att.path.clone();
                let bytes =
                    tokio::task::spawn_blocking(move || faro_core::paths::read_private(&path))
                        .await
                        .map_err(|e| BackendError::Storage(e.to_string()))?
                        .map_err(|e| BackendError::Storage(e.to_string()))?;
                specs.push((convert::attachment_spec(att, bytes.len()), bytes));
            }
            let uploaded = Box::pin(self.manager.clone().upload_attachments(specs))
                .await
                .map_err(|e| {
                    tracing::warn!(error = %e, "uploading attachments failed");
                    backend_error(&e)
                })?;
            uploaded
                .into_iter()
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| {
                    tracing::warn!(error = %e, "attachment upload rejected");
                    BackendError::Network(e.to_string())
                })?
        };
        let message = convert::text(&msg, pointers, group);
        if let (ConversationId::Direct(peer), Some(secs)) =
            (to, msg.expires_in_secs.filter(|&s| s > 0))
            && let ServiceId::Aci(uuid) = peer
        {
            let mut store = self.manager.store().clone();
            let thread = Thread::Contact(convert::signal_id(peer));
            if matches!(store.expire_timer(&thread).await, Ok(None)) {
                match store.contact_by_id(&convert::signal_id(peer)).await {
                    Ok(Some(mut contact)) => {
                        contact.expire_timer = secs;
                        let _ = store.save_contact(&contact).await;
                    }
                    Ok(None) => {
                        let contact = presage::model::contacts::Contact {
                            uuid,
                            phone_number: None,
                            name: String::new(),
                            verified: presage::libsignal_service::proto::Verified::default(),
                            profile_key: Vec::new(),
                            expire_timer: secs,
                            expire_timer_version: 1,
                            inbox_position: 0,
                            avatar: None,
                        };
                        let _ = store.save_contact(&contact).await;
                    }
                    Err(_) => {}
                }
            }
        }
        self.deliver(to, message, msg.sent_at.as_millis()).await
    }

    async fn react(
        &self,
        conversation: ConversationId,
        target: MessageRef,
        change: ReactionChange,
    ) -> Result<()> {
        let now = now_millis();
        let message = convert::reaction(target, change, now, self.group_of(conversation)?);
        self.deliver(conversation, message, now).await
    }

    async fn edit(
        &self,
        conversation: ConversationId,
        target: MessageRef,
        edit: OutgoingEdit,
    ) -> Result<()> {
        let message = convert::edit(target, &edit, self.group_of(conversation)?);
        self.deliver(conversation, message, edit.edited_at.as_millis())
            .await
    }

    async fn delete_for_everyone(
        &self,
        conversation: ConversationId,
        target: MessageRef,
    ) -> Result<()> {
        let now = now_millis();
        let message = convert::delete(target, now, self.group_of(conversation)?);
        self.deliver(conversation, message, now).await
    }

    /// One read receipt per sender, for all their messages at once (unless
    /// `receipts` is off), and a read sync to our own devices so the phone
    /// clears them too (D71, D180). Each is tried even if another failed; the
    /// first error is returned.
    async fn mark_read(&self, messages: &[MessageRef], receipts: bool) -> Result<()> {
        let mut outcome = Ok(());
        for (sender, receipt) in convert::read_receipts(messages, self.me, receipts) {
            let sent = self
                .deliver(ConversationId::Direct(sender), receipt, now_millis())
                .await;
            outcome = outcome.and(sent);
        }
        let sync = convert::read_sync(messages, self.me);
        if !sync.read.is_empty() {
            let sync = SyncMessage {
                // Padded like presage's own sync messages.
                padding: SyncMessage::with_padding(&mut rand::rng()).padding,
                ..sync
            };
            // To our own account: only our other devices get it.
            let sent = self
                .deliver(ConversationId::Direct(self.me), sync, now_millis())
                .await;
            outcome = outcome.and(sent);
        }
        outcome
    }

    async fn send_typing(&self, to: ConversationId, state: TypingState) -> Result<()> {
        let now = now_millis();
        let group = match to {
            ConversationId::Direct(_) => None,
            ConversationId::Group(group) => Some(group),
        };
        self.deliver(to, convert::typing(state, now, group), now)
            .await
    }

    async fn fetch_attachment(&self, attachment: &AttachmentRef) -> Result<Vec<u8>> {
        let pointer = convert::decode_pointer(&attachment.id).ok_or_else(|| {
            BackendError::Protocol("attachment pointer is missing or malformed".into())
        })?;
        Box::pin(self.manager.clone().get_attachment(&pointer))
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "downloading an attachment failed");
                backend_error(&e)
            })
    }

    /// presage keeps what it fetches (by person and profile key, or by
    /// group) and never checks it again: `faro refresh-pictures` clears that
    /// cache along with faro's (D160).
    async fn fetch_picture(&self, conversation: ConversationId) -> Result<Option<Vec<u8>>> {
        let mut manager = self.manager.clone();
        let fetch = async {
            match conversation {
                ConversationId::Direct(id) => {
                    // Only accounts (ACIs) have profiles.
                    let ServiceId::Aci(uuid) = id else {
                        return Ok(None);
                    };
                    let key = if id == self.me {
                        self.manager.registration_data().profile_key()
                    } else {
                        self.manager
                            .store()
                            .profile_key(&convert::signal_id(id))
                            .await
                            .ok()
                            .flatten()
                            // Not known yet: try again another run.
                            .ok_or(BackendError::NotFound)?
                    };
                    Box::pin(manager.retrieve_profile_avatar_by_uuid(uuid, key))
                        .await
                        .map_err(|e| backend_error(&e))
                }
                ConversationId::Group(group) => {
                    let context = self.group_context(group)?;
                    Box::pin(manager.retrieve_group_avatar(context))
                        .await
                        .map_err(|e| backend_error(&e))
                }
            }
        };
        match tokio::time::timeout(PICTURE_TIMEOUT, fetch).await {
            Ok(result) => result,
            Err(_) => Err(BackendError::Network("fetching a picture timed out".into())),
        }
    }
}

/// What the receive loop remembers between messages.
#[derive(Default)]
struct Seen {
    /// People announced to the app this run (as `ContactUpdated`).
    people: HashSet<ServiceId>,
    /// The phone was asked for its contacts this run.
    asked_for_contacts: bool,
}

/// Receive until the app goes away, reconnecting with backoff.
async fn receive(backend: PresageBackend, events: mpsc::Sender<BackendEvent>) {
    /// Require two consecutive `Unlinked` handshake rejections before stopping
    /// permanently, hedging against a one-off server blip (~1 s delay).
    const UNLINKED_CONFIRMATIONS: u8 = 2;
    const MAX_RETRY_AFTER: Duration = Duration::from_secs(300);

    let mut seen = Seen::default();
    let mut backoff = BACKOFF.0;
    let mut consecutive_unlinked: u8 = 0;
    loop {
        if events
            .send(BackendEvent::Connection(ConnectionState::Connecting))
            .await
            .is_err()
        {
            return;
        }
        let mut sleep_for = None;
        let mut manager = backend.manager.clone();
        match Box::pin(manager.receive_messages()).await {
            Ok(mut stream) => {
                tracing::info!("connected to Signal");
                if events
                    .send(BackendEvent::Connection(ConnectionState::Connected))
                    .await
                    .is_err()
                {
                    return;
                }
                backoff = BACKOFF.0;
                consecutive_unlinked = 0;
                while let Some(received) = stream.next().await {
                    if !on_received(&backend, &events, &mut seen, received).await {
                        return;
                    }
                }
                tracing::info!("disconnected from Signal");
            }
            Err(error) => {
                let error = backend_error(&error);
                tracing::warn!(%error, "connecting to Signal failed");
                if error == BackendError::Unlinked {
                    consecutive_unlinked = consecutive_unlinked.saturating_add(1);
                    if consecutive_unlinked >= UNLINKED_CONFIRMATIONS {
                        let _ = events
                            .send(BackendEvent::Connection(ConnectionState::Unlinked))
                            .await;
                        let _ = events.send(BackendEvent::Error(error)).await;
                        return;
                    }
                    tracing::warn!(
                        "Signal rejected the connection as unlinked; retrying once to confirm"
                    );
                    sleep_for = Some(BACKOFF.0);
                } else if error == BackendError::Deprecated {
                    let _ = events
                        .send(BackendEvent::Connection(ConnectionState::Deprecated))
                        .await;
                    let _ = events.send(BackendEvent::Error(error)).await;
                    return;
                } else {
                    consecutive_unlinked = 0;
                    if let BackendError::RateLimited {
                        retry_after: Some(delay),
                    } = error
                    {
                        sleep_for = Some(delay.clamp(BACKOFF.0, MAX_RETRY_AFTER));
                    }
                    if events.send(BackendEvent::Error(error)).await.is_err() {
                        return;
                    }
                }
            }
        }
        if events
            .send(BackendEvent::Connection(ConnectionState::Disconnected))
            .await
            .is_err()
        {
            return;
        }
        if let Some(delay) = sleep_for {
            tokio::time::sleep(delay).await;
        } else {
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(BACKOFF.1);
        }
    }
}

/// Handle one item from presage. `false` once the app is gone.
async fn on_received(
    backend: &PresageBackend,
    events: &mpsc::Sender<BackendEvent>,
    seen: &mut Seen,
    received: Received,
) -> bool {
    match received {
        Received::QueueEmpty => {
            tracing::debug!("caught up with queued messages");
            if !seen.asked_for_contacts {
                seen.asked_for_contacts = true;
                backend.request_contacts();
                backend.sync_stored_contacts();
            }
            true
        }
        Received::DecryptionError(_) => {
            tracing::warn!("a message couldn't be decrypted");
            true
        }
        Received::Contacts => {
            tracing::info!("contacts synced from the phone");
            backend.keep_stored_contacts().await;
            let Ok(contacts) = backend.contacts().await else {
                return true;
            };
            for contact in contacts {
                let id = contact.service_id;
                seen.people.insert(id);
                if events
                    .send(BackendEvent::ContactUpdated(contact))
                    .await
                    .is_err()
                {
                    return false;
                }
                if let Some(update) = backend.identity_update(id).await
                    && events
                        .send(BackendEvent::IdentityUpdated(update))
                        .await
                        .is_err()
                {
                    return false;
                }
            }
            true
        }
        Received::Content(content) => {
            let sender = convert::service_id(&content.metadata.sender);
            let sent_at_ms = u64::try_from(content.metadata.client_timestamp.timestamp_millis())
                .unwrap_or_else(|_| now_millis());
            if let Some((key, revision)) = convert::group_of(&content)
                && !announce_group(backend, events, key, revision, sender, sent_at_ms, true).await
            {
                return false;
            }
            if sender != backend.me {
                if seen.people.insert(sender) {
                    if events
                        .send(BackendEvent::ContactUpdated(backend.contact(sender).await))
                        .await
                        .is_err()
                    {
                        return false;
                    }
                    recheck_profile(backend.clone(), events.clone(), sender);
                }
                if !backend.check_identity(sender, events).await {
                    return false;
                }
            }
            if let Some(sync) = convert::verified_sync(&content, backend.me)
                && !apply_verified_sync(backend, events, sync).await
            {
                return false;
            }
            for mut event in convert::events(&content, backend.me) {
                if let BackendEvent::Message(ref mut message) = event {
                    expand_long_text(backend, message).await;
                }
                apply_request_or_block_sync(backend, &event).await;
                if events.send(event).await.is_err() {
                    return false;
                }
            }
            true
        }
    }
}

/// When an incoming or synced message carries Signal's `text/x-signal-plain`
/// attachment, fetch its UTF-8 body immediately and fold it into `message.body`
/// so the full text is stored and shown at once. If fetching fails, the
/// attachment remains on `message` so auto-download can retry it later.
async fn expand_long_text(backend: &PresageBackend, message: &mut faro_core::domain::Message) {
    let Some(att) = message
        .attachments
        .iter()
        .find(|a| {
            a.is_long_text()
                && !a.id.0.is_empty()
                && a.size
                    .is_none_or(|s| s <= faro_core::domain::LONG_TEXT_MAX_BYTES)
        })
        .cloned()
    else {
        return;
    };
    match backend.fetch_attachment(&att).await {
        Ok(bytes)
            if u64::try_from(bytes.len()).unwrap_or(u64::MAX)
                <= faro_core::domain::LONG_TEXT_MAX_BYTES =>
        {
            if let Ok(full_text) = String::from_utf8(bytes)
                && !full_text.is_empty()
            {
                message.body = Some(faro_core::domain::MessageBody::new(full_text));
                message.attachments.retain(|a| !a.is_long_text());
            }
        }
        Ok(_) => {
            tracing::warn!("text/x-signal-plain attachment exceeded size limit");
        }
        Err(error) => {
            tracing::warn!(%error, "fetching text/x-signal-plain attachment on receive failed; will retry on open");
        }
    }
}

async fn apply_request_or_block_sync(backend: &PresageBackend, event: &BackendEvent) {
    if let BackendEvent::BlockedSynced { conversations } = event {
        let mut blocked = backend.blocked.borrow_mut();
        blocked.clear();
        blocked.extend(conversations.iter().copied());
    } else if let BackendEvent::MessageRequestResponded {
        conversation,
        action,
    } = event
    {
        match action {
            MessageRequestAction::Block
            | MessageRequestAction::BlockAndDelete
            | MessageRequestAction::BlockAndSpam => {
                backend.blocked.borrow_mut().insert(*conversation);
            }
            MessageRequestAction::Accept | MessageRequestAction::Unblock => {
                backend.blocked.borrow_mut().remove(conversation);
            }
            MessageRequestAction::Delete | MessageRequestAction::Spam => {}
        }
        if matches!(
            action,
            MessageRequestAction::Delete
                | MessageRequestAction::BlockAndDelete
                | MessageRequestAction::Spam
                | MessageRequestAction::BlockAndSpam
        ) {
            backend.purge_thread(*conversation).await;
        }
    }
}

async fn apply_verified_sync(
    backend: &PresageBackend,
    events: &mpsc::Sender<BackendEvent>,
    sync: convert::VerifiedSync,
) -> bool {
    let mut store = backend.manager.store().clone();
    if let Ok(Some(mut contact)) = store.contact_by_id(&convert::signal_id(sync.peer)).await {
        contact
            .verified
            .set_state(convert::proto_verification_state(sync.state));
        if let Some(key) = &sync.identity_key {
            contact.verified.identity_key = Some(key.clone());
        }
        let _ = store.save_contact(&contact).await;
    }
    if let Some(mut update) = backend.identity_update(sync.peer).await {
        if sync.identity_key.is_none()
            || backend.peer_identity_key(sync.peer).await == sync.identity_key
        {
            update.verified = Some(sync.state);
        }
        if events
            .send(BackendEvent::IdentityUpdated(update))
            .await
            .is_err()
        {
            return false;
        }
    }
    true
}

/// Tell the app about a group the first time it's seen and when it changes.
async fn announce_group(
    backend: &PresageBackend,
    events: &mpsc::Sender<BackendEvent>,
    key: MasterKey,
    revision: u32,
    sender: ServiceId,
    sent_at_ms: u64,
    announce_joiners: bool,
) -> bool {
    let id = convert::group_id(&key);
    let previous = backend.groups.borrow().get(&id).cloned();
    if previous.as_ref().is_some_and(|g| g.revision >= revision) {
        return true;
    }
    // presage stored the group (fetched from the server) before handing
    // the message over.
    let Ok(Some(group)) = backend.manager.store().group(key).await else {
        return true;
    };
    if backend.allows_group(id) {
        for member in &group.members {
            backend
                .save_profile_key(Uuid::from(member.aci), member.profile_key)
                .await;
        }
    }
    let members: Vec<ServiceId> = group
        .members
        .iter()
        .map(|m| ServiceId::Aci(Uuid::from(m.aci)))
        .collect();
    let timer_secs = group
        .disappearing_messages_timer
        .and_then(|t| (t.duration > 0).then_some(t.duration));
    let joined = if announce_joiners {
        joined_members(&members, previous.as_ref(), backend.me)
    } else {
        Vec::new()
    };
    let sys_events = previous
        .as_ref()
        .map(|old| {
            convert::group_diff(
                &old.title,
                &old.members,
                old.timer_secs,
                &group.title,
                &members,
                timer_secs,
            )
        })
        .unwrap_or_default();
    backend.groups.borrow_mut().insert(
        id,
        KnownGroup {
            key,
            revision: group.revision.max(revision),
            title: group.title.clone(),
            members: members.clone(),
            timer_secs,
        },
    );
    if events
        .send(BackendEvent::GroupUpdated(Group {
            id,
            title: group.title,
            members,
        }))
        .await
        .is_err()
    {
        return false;
    }
    // After the group, so the allowlist guard knows its members.
    if !joined.is_empty() {
        backend.announce_members(joined);
    }
    if events
        .send(BackendEvent::DisappearingTimer {
            conversation: ConversationId::Group(id),
            seconds: timer_secs,
        })
        .await
        .is_err()
    {
        return false;
    }
    send_group_system_events(events, id, sender, backend.me, sent_at_ms, sys_events).await
}

fn joined_members(
    members: &[ServiceId],
    previous: Option<&KnownGroup>,
    me: ServiceId,
) -> Vec<ServiceId> {
    members
        .iter()
        .copied()
        .filter(|m| *m != me && previous.is_none_or(|old| !old.members.contains(m)))
        .collect()
}

async fn send_group_system_events(
    events: &mpsc::Sender<BackendEvent>,
    id: GroupId,
    sender: ServiceId,
    me: ServiceId,
    sent_at_ms: u64,
    sys_events: Vec<faro_core::domain::SystemEvent>,
) -> bool {
    let direction = if sender == me {
        Direction::Outgoing(DeliveryStatus::Sent)
    } else {
        Direction::Incoming
    };
    for (idx, sys_event) in sys_events.into_iter().enumerate() {
        let ts = Timestamp::from_millis(sent_at_ms.saturating_add(idx as u64));
        if events
            .send(BackendEvent::Message(Message::system(
                ConversationId::Group(id),
                sender,
                ts,
                direction,
                sys_event,
            )))
            .await
            .is_err()
        {
            return false;
        }
    }
    true
}

/// presage fetches a new sender's profile in the background: announce the
/// contact again once it has had time to.
fn recheck_profile(backend: PresageBackend, events: mpsc::Sender<BackendEvent>, id: ServiceId) {
    tokio::task::spawn_local(async move {
        tokio::time::sleep(PROFILE_RECHECK).await;
        backend.fetch_profile(id).await;
        let _ = events
            .send(BackendEvent::ContactUpdated(backend.contact(id).await))
            .await;
    });
}

#[cfg(test)]
mod tests {
    use reqwest::StatusCode;
    use reqwest_websocket::HandshakeError;

    use super::*;

    fn ws_status(status: StatusCode) -> ServiceError {
        ServiceError::from(reqwest_websocket::Error::Handshake(
            HandshakeError::UnexpectedStatusCode(status),
        ))
    }

    #[test]
    fn ws_401_maps_to_unlinked() {
        assert_eq!(
            service_error(&ws_status(StatusCode::UNAUTHORIZED)),
            BackendError::Unlinked
        );
    }

    #[test]
    fn ws_429_maps_to_rate_limited() {
        assert_eq!(
            service_error(&ws_status(StatusCode::TOO_MANY_REQUESTS)),
            BackendError::RateLimited { retry_after: None }
        );
    }

    #[test]
    fn ws_499_and_deprecated_version_map_to_deprecated() {
        let s499 = StatusCode::from_u16(499).unwrap();
        assert_eq!(service_error(&ws_status(s499)), BackendError::Deprecated);
        assert_eq!(
            service_error(&ServiceError::DeprecatedVersion),
            BackendError::Deprecated
        );
    }

    #[test]
    fn ws_403_and_502_stay_network_with_status_detail() {
        let err_403 = service_error(&ws_status(StatusCode::FORBIDDEN));
        let BackendError::Network(detail_403) = err_403 else {
            panic!("expected Network for 403, got {err_403:?}");
        };
        assert!(detail_403.contains("403"), "got: {detail_403}");
        assert!(
            detail_403.contains("websocket upgrade failed"),
            "got: {detail_403}"
        );

        let err_502 = service_error(&ws_status(StatusCode::BAD_GATEWAY));
        let BackendError::Network(detail_502) = err_502 else {
            panic!("expected Network for 502, got {err_502:?}");
        };
        assert!(detail_502.contains("502"), "got: {detail_502}");
    }

    #[test]
    fn format_presage_error_surfaces_unlinked_deprecated_and_ws_status() {
        let unlinked: presage::Error<SqliteStoreError> = ws_status(StatusCode::UNAUTHORIZED).into();
        let text = format_presage_error(&unlinked);
        assert!(text.contains("faro link"), "got: {text}");

        let dep: presage::Error<SqliteStoreError> =
            ws_status(StatusCode::from_u16(499).unwrap()).into();
        let dep_text = format_presage_error(&dep);
        assert!(dep_text.contains("update faro"), "got: {dep_text}");

        let net: presage::Error<SqliteStoreError> =
            ws_status(StatusCode::SERVICE_UNAVAILABLE).into();
        let net_text = format_presage_error(&net);
        assert!(net_text.contains("503"), "got: {net_text}");
    }

    #[test]
    fn sender_and_profile_wrapped_service_errors_unwrap() {
        let sender_err: presage::Error<SqliteStoreError> =
            MessageSenderError::ServiceError(ws_status(StatusCode::UNAUTHORIZED)).into();
        assert_eq!(backend_error(&sender_err), BackendError::Unlinked);

        let profile_err: presage::Error<SqliteStoreError> =
            ProfileManagerError::ServiceError(ServiceError::DeprecatedVersion).into();
        assert_eq!(backend_error(&profile_err), BackendError::Deprecated);
    }
}
