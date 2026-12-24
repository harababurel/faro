# Manual test checklist

Checks that agents can't do: they need a real terminal, real eyes and real hands (AGENTS.md rule 10). Agents add an item here whenever a change affects rendering, input, mouse, colours or emoji. The owner ticks items off and notes the terminal, OS and whether tmux/SSH were involved.

Run the demo (it keeps its own data directory, so the real one stays clean; D87):

```sh
cargo run --release -- demo
```

Terminal matrix (DESIGN §15): kitty, WezTerm, Ghostty, iTerm2, Alacritty, foot; each with and without tmux; locally and over SSH; macOS and Linux. Not every item needs every combination: **kitty + tmux over SSH** and **macOS Terminal/iTerm2** are the priorities.

## M3: TUI skeleton

- [ ] **Startup:** the conversation list and the last open conversation (or, on a fresh data dir, the first conversation that gets a message) appear within a second; names, not phone numbers or IDs.
- [ ] **Live updates:** new demo messages appear in the open conversation and bump unread counts in the sidebar and footer; "… is typing" shows and clears.
- [ ] **Flood:** `cargo run --release -- demo --activity 2 --no-faults`. Typing in the input box stays instant (no visible lag or dropped keys) while hundreds of messages a second arrive. `Ctrl+Q` exits within a second.
- [ ] **Keys:** `Alt+J`/`Alt+K` switch conversations; `Alt+↓`/`Alt+↑` do too unless tmux takes them (it does in the owner's setup, D36). On macOS this needs Option sent as Alt/Meta (kitty `macos_option_as_alt yes`, iTerm2 Left Option → `Esc+`, Terminal.app "Use Option as Meta key"); otherwise Option+J types `∆`. `Alt+S`/`Alt+I` toggle the sidebars. `Esc` clears a notice in the footer.
- [ ] **Quit:** `Ctrl+Q` quits; `Ctrl+C` shows a hint and quits on the second press. In both cases the terminal is fully restored: normal screen, cursor visible, echo on, no mouse escape garbage when moving the mouse afterwards.
- [ ] **Signals:** `kill <pid>` (SIGTERM) and closing the SSH session or tmux pane (SIGHUP) leave no broken terminal and the log ends with "faro exiting".
- [ ] **Resize:** shrinking the window below ~110 columns hides the info sidebar, below ~70 the conversation list; nothing overlaps or panics at very small sizes (e.g. 20×5).
- [ ] **Colours:** truecolour renders the amber theme correctly, with a painted dark background (no terminal-background "holes"). Under tmux, check `set -as terminal-features ",*:RGB"` is needed and works.
- [ ] **Flicker:** no tearing or flicker during the flood (synchronized output, DEC 2026). Note terminals that flicker.
- [ ] **Mouse:** mouse capture is on (clicks do nothing yet, which is expected in M3); `Shift`+drag still selects text natively.
- [x] **Emoji widths (known issue, seen by the owner on first try; measured, fixed in M4.5, D47):** in "Climbing 🧗" and other emoji-heavy chats, note which emoji shift the right border. Expected offenders under tmux: emoji with a variation selector (☺️ ✌️ ❤️), flags (🇵🇹), ZWJ sequences (🧗‍♀️, family emoji), skin tones. Record terminal + tmux version; this feeds the emoji width fallback (DESIGN §7.3, PLAN M4.5). Run `python3 tools/emoji_widths.py` inside the tmux where faro runs and directly in the terminal (outside tmux), and keep the output.
- [ ] **Text safety:** no message can change terminal state (title, colours, cursor); control characters show as `�`.

## M4: interactions

- [ ] **Focus:** `Tab`/`Shift+Tab` move the highlighted border between conversations, messages and input; the footer hints change with it; the cursor shows only when the input has focus. `Esc` and `Enter` return to the input.
- [ ] **Sidebar keys:** with the sidebar focused, `j`/`k` and `↑`/`↓` switch conversations, `g`/`G` jump to first/last.
- [ ] **Scrolling:** `PgUp`/`PgDn` from the input; `j`/`k`, `g`/`G` with the messages focused. While scrolled up, new demo messages don't move the view and the "↓ N new messages" badge counts them; `G`/`End`/`PgDn` back to the bottom clears it. Scrolling to the top of a long conversation keeps loading older messages without jumping.
- [ ] **Mouse:** clicking a conversation opens it (and you can type straight away); the wheel scrolls messages over the message area and the list over the sidebar; under tmux this needs `set -g mouse on`. Check that `Shift`+drag (or your terminal's bypass modifier) still selects text.
- [ ] **Input editing:** `Alt+Enter` and `Ctrl+J` add a line; `←/→`, `↑/↓` between lines, `Home/End`, `Ctrl+A/E`; word moves with `Alt+←/→` (Option+arrows on macOS), `Ctrl+←/→`, `Alt+B/F`; `Ctrl+W` / `Alt+Backspace` delete a word; `Ctrl+U`/`Ctrl+K`. The cursor lands in the right cell after emoji and CJK text. In kitty without tmux, check whether `Shift+Enter` adds a line (it won't yet: needs the kitty keyboard protocol).
- [ ] **Paste:** pasting several lines puts them all in the input box, line breaks kept, nothing sent. Works under tmux too.
- [ ] **Drafts:** type something, switch conversation and back: still there. Type, quit, restart: still there. Type, `kill -9` faro after a couple of seconds, restart: still there.
- [ ] **Sending:** type and press `Enter`: the message appears at once with `◌`, then `✓`, `✓✓` and a coloured `✓✓` as the demo "delivers" and "reads" it; sometimes someone replies. The input and the conversation's draft are empty afterwards (restart to check). Pressing `Enter` on a blank or spaces-only input does nothing. Sending while scrolled up jumps to the bottom.
- [ ] **Selection:** `↑` on an empty input highlights the newest message (tinted row, `▌` bar); `k`/`j` move through messages and the view follows, including up into older history; `↓` past the newest puts you back in the input. `Tab` into the messages and clicking a message select too. Check the tint is visible but subtle in your terminal's colours.
- [ ] **Reply:** `r` on a message shows "↳ Replying to …" above the input; send: the new message shows the quote. `Esc` before sending cancels the reply.
- [ ] **React:** `+` opens the picker just above the message; `1`–`6` or arrows + `Enter` add a reaction (shown under the message); picking the same one again removes it. Check the emoji line up in kitty and under tmux.
- [ ] **Copy:** `y` copies the message text: paste it in another app on your *local* machine, both directly and over SSH. Under tmux this needs `set -g set-clipboard on`.
- [ ] **Links:** send yourself a message with a link (e.g. `see https://signal.org.`), select it, press `o`: locally the browser opens on the link without the full stop; over SSH it's copied instead (footer says so). A message with two links shows a menu.
- [ ] **Menu:** `Enter` on a message (or right-click) shows the action menu above it; `↑↓` + `Enter` or the letter shortcuts work; `Esc` or a click closes it. On a failed message ("! not sent"), the menu offers "Retry sending" first.
- [ ] **Pin:** `Tab` to the sidebar, `p` pins the highlighted conversation under "─ Pinned" (footer: "Pinned (Alt+N opens it)"); pin a second one, then `K`/`J` reorder them. `Alt+1`/`Alt+2` open them from the input (on macOS this needs Option as Alt). Under tmux, check `Alt+digit` isn't taken by your tmux config (`bind -n M-1` etc.).
- [ ] **Hide:** `h` hides the open conversation and the next one opens; it shows up again in the list as soon as a demo message arrives in it.
- [ ] **Archive:** `a` archives; the list ends with "› Archive (N)". `A` (or clicking that row) shows the archive with "Archived" and "Hidden until a message" sections and a "‹ Chats" row at the top; `a`/`h` there bring a conversation back. New messages don't unarchive.
- [ ] **Mute:** `m` opens the mute picker next to the conversation; `1`–`5` or arrows + `Enter`. The conversation turns dim (name, dot and count) and drops out of the footer's unread total; `Alt+I` shows "Muted until …". `m` again unmutes. Check the dim colour still reads well.
- [ ] **Allowlist:** `l` on two conversations, then `L`: the title says "Conversations · allowlist" and only those (plus pinned ones) remain; the rest are in the archive under "Not on the allowlist". Quit and restart: still in allowlist mode. `L` again turns it off.
- [ ] **Conversation menu:** `Space` in the sidebar, or right-clicking a conversation (without opening it), shows its menu beside the list; the letter shortcuts work (including `h`, which in menus is Hide, not a move).
- [ ] **Persistence:** pins, mutes, hidden, archived and allowlist all survive a restart.
- [ ] **Keys after the key map rewrite (D43):** everything above still works the same, and the footer hints look as before in each pane (input, sidebar, archive, messages).
- [ ] **Palette:** `Ctrl+P` opens a box near the top over the conversation; type `@mic`: matched letters are highlighted, `Enter` opens Michael Scott. Try `>mute 8` (mutes the open conversation for 8 hours), `@` (conversations, hidden/archived ones marked), `?` (keybinding list), `:` (settings). Since D52 the palette is a tree; see "Palette tree" below. Run a command, reopen: it's on top. Arrows, `Tab`, `Ctrl+N/P`, wheel and clicking a result work; clicking outside or `Esc` closes. The cursor sits in the query box. Check under tmux that `Ctrl+P` reaches faro (not bound in your tmux config). Known: where the box overlaps emoji in the sidebar, its left edge can look broken under tmux (the emoji width issue, M8 task 2).
- [ ] **Help:** `F1` anywhere, or `?` in the sidebar or message pane, opens the keybinding list; `?` in the input types a `?`.
- [ ] **Bulk hide:** palette → "Hide conversations inactive for 1 week": old demo conversations disappear into the archive's "Hidden until a message"; one comes back when a message arrives.
- [ ] **Read only when seen:** with `set -g focus-events on` in tmux, switch to another tmux window (or another app) while a demo message arrives in the open conversation: the sidebar count goes up and a "new messages" rule appears. Come back: the count clears. Same when scrolled up with `PgUp`: the count clears once you scroll back to the bottom. Without `focus-events`, the count clears on your next key press instead.
- [ ] **Typing indicators** can't be seen in the demo (it ignores them); check them in M7 on the test account's phone: "typing…" appears while you type, disappears ~3 s after you stop, and when you switch conversation.
- [ ] **Bubbles (D45):** the default layout. Others' messages sit on the left in a cool-coloured box, yours on the right in a warm one; times and ticks at the bottom right inside each box; reactions just under it; in groups the name is above the first bubble of a run. Check the two colours are distinct from each other, from the background and from the selection tint, in kitty and under tmux. Emoji in bubbles may push the right edge out by a cell under tmux (the emoji width issue, M8 task 2).
- [ ] **Selection over bubbles:** `↑` on an empty input: the selected bubble's rows get the tint and `▌` bar across the pane; check it's obvious which message is selected, including your own (right-hand) ones.
- [ ] **Layout switch:** palette → `:` Message layout › IRC: the classic `time  name  text` view; "bubbles" switches back. Quit and restart: the last choice is kept (it's in the config file now).
- [ ] **Failed sends:** run `faro demo` without `--no-faults` and send while the footer says offline: the message shows `! not sent` in red with an error notice. Quit right after sending and restart: a message that hadn't been confirmed shows `! not sent`, not `◌`.


## Palette tree (D52)

- [ ] **Root and levels:** `Ctrl+P` shows five categories (Chats, Themes, Settings, Commands, Keys) with `›` after each and the title "Command palette". `Enter` on Settings: the title becomes "Settings"; `colo` + `→` on Colours: "Settings › Colours", its values with `●` on the current one. `←` goes back with Colours still selected; `Backspace` on the empty query goes back again. `Esc` closes from any level.
- [ ] **Typing filters the level only:** at the root, `mic` shows "No matches (@ chats, …)"; `@mic` jumps into Chats and finds Michael Scott. `>mute 8` + `Enter` mutes the open conversation for 8 hours. `?` lists the keys; `F1` and `?` outside the input open Keys directly, and `Backspace` from there shows the root.
- [ ] **Cursor keys in a query:** type `abc` in a level: `←` moves the cursor (doesn't go up) until it's at the start; `→` moves it back, and at the end opens the selected category.
- [ ] **Mouse:** the wheel moves the selection; clicking a category opens it, clicking a command runs it; clicking outside closes.
- [ ] **Footer:** at the root it lists `@ chats · : settings · > commands · ? keys`; below the root `← back`; at Settings `enter flip/open`.

## One settings list and colour-depth notes (D57)

- [ ] **The list:** `Ctrl+P`, `:`: every setting at once under bold, dim section headers (Appearance, Notifications, Conversations, Input), each with its current value on the right; the multi-value settings end in `›`. Say whether it reads well and whether the headers stand out enough from the settings.
- [ ] **Headers are skipped:** `↑`/`↓` never stop on a header (and wrap from Colours to Mouse and back); `PgUp`/`PgDn` and the wheel don't either; clicking a header does nothing.
- [ ] **Filtering:** `:bell` shows only "Notifications" and Bell; `:notif` shows both notification settings; `:zzz` says "No matches".
- [ ] **Flip in place:** `:bell` + `Enter`: the row turns `off`, the footer says `bell off`, the palette stays open with `bell` still typed; `Enter` again turns it back on. Same with a click on Mouse (then the mouse is off, so turn it back with the keyboard). The config file changes each time.
- [ ] **Values:** `Enter` on Colours, Emoji, Message layout or Bubble style opens its values (`●` on the current one); choosing one applies it and closes.
- [ ] **Themes once:** themes are only at the root (`Ctrl+P`, Themes); the settings list has no Theme row (D60).
- [ ] **256-colour note:** `env -u TMUX COLORTERM= TERM=xterm-256color faro demo …` (outside tmux, or forced with `Settings › Colours › 256`): Themes shows a dim line "256 colours: themes are approximated (truecolor: Settings › Colours)" above the list. Preview solarized: its blue background turns grey, as the README says. At truecolor there's no note.
- [ ] **16-colour note:** `Settings › Colours › 16`: Themes says "16 colours: the system theme is drawn; others need 256 colours or more". Choose `nord`: the notice says "Theme: nord (drawn as system until 256 colours or more)", faro stays in `system`, and `theme = "nord"` is in the file. `Settings › Colours › auto` (in kitty): nord appears.

## M4.5: emoji widths (D47)

- [ ] **Plain ssh, tmux:** run `faro demo` in the usual tmux with some traffic (default activity). Borders, unread counts and bubbles stay straight in emoji-heavy chats (Kelly Kapoor 💁🏽‍♀️, Scranton Branch 📄, Party Planning Committee…, Michael Scott). This includes the ratatui fix, which affected every terminal.
- [ ] **Through mosh:** attach the same tmux session through mosh. Within a couple of seconds of focusing the faro pane, a notice says mosh was detected, emoji switch to the compatible form (❤️ → ❤, families split into people) and borders are straight in the faro pane. Other panes (e.g. the coding harness) can still look wrong through mosh; faro can't fix those.
- [ ] **Detach mosh, keep ssh:** after the mosh client detaches, focusing faro switches back to full emoji with a notice.
- [ ] **Override:** `faro demo --emoji compatible` and `--emoji full` keep that mode whatever is attached (no notices).
- [ ] **Ctrl+L** repaints the whole screen without quitting or freezing.
- [ ] **Palette over emoji:** open `Ctrl+P` and resize the pane so the palette's left border lands on sidebar emoji. The border stays unbroken (the emoji under it is blanked).
- [ ] **Copy keeps the original:** in compatible mode, select a message with ❤️ or a family emoji, `y`, paste elsewhere. The original emoji are pasted.
- [ ] **Half flags:** a lone regional indicator shows as a letter (needs a real message containing one; the demo has none, so this waits for M7).


## Emoji glitches under tmux (D55)

- [ ] **Flags over ssh:** `faro demo --emoji full` in your usual tmux, attached over plain ssh. In Party Planning Committee, find Kelly's `summer party theme: AROUND THE WORLD 🌍✨ 🇮🇳 🇯🇵 🇲🇽 🇮🇹 🇫🇷 🇩🇪` message (the next lines have 🏴‍☠️ and 🏳️‍🌈) and scroll it up and down past the top and bottom (`PgUp`/`PgDn`, wheel) for a while, also with the sidebar's `Tanaka-san 🇯🇵 · supplier` visible: no tofu, stray characters or shifted border pipes. Detach and re-attach tmux, switch windows away and back: still clean.
- [ ] **Flags through mosh:** the same through mosh (compatible mode, auto-detected): flags show as letters (`RO DE JP`), the rainbow and pirate flags as their parts; no trail while scrolling.
- [ ] **Skin tones:** reactions and messages with 🫶🏽 (and 👍🏽) stay aligned. 👍🏽 keeps its tone; 🫶🏽 is drawn without one (tmux can't join that tone; expected).
- [ ] **✌ and friends:** Michael's `Welcome to the family!!! ☺️ ✌️` message (in his chat) keeps the bubble's right edge and the border straight in tmux over ssh; through mosh it shows the simpler forms and is straight too.
- [ ] **ZWJ sequences without VS16:** type `🧗‍♀` or `❤‍🔥` without the trailing VS16 (e.g. paste them from a terminal `printf '\U1F9D7\u200d\u2640'`) into the input: the cursor and the input border stay where they should; faro shows them fully qualified (🧗‍♀️, ❤️‍🔥).
- [ ] **Stale mosh clients:** `tmux list-clients -t faro`. If an old mosh client is listed while you're on ssh, faro stays in compatible mode. Detach it (`tmux detach-client -t <tty>`) and focus faro: it switches back to full emoji with a notice.
- [ ] **Directly in kitty (no tmux):** `faro demo` in a kitty window: flags and emoji look right and the borders are straight.

## Bubble styles (D58)

Run `faro demo --config /tmp/faro-test.toml` (bubbles is the default layout). `Settings › Bubble style` in the palette switches between auto, rounded, bar and mixed (D66).

- [ ] **Rounded in kitty, directly:** with `auto`, faro in a plain kitty window draws rounded bubbles. One-line bubbles are pills: half circles at both ends that meet the fill with no seam. Taller bubbles have edges above and below, two thirds of a row high, with diagonal corners that read as rounded and meet the fill without a gap or lighter line. Check at two or three font sizes and with a couple of fonts (kitty draws these glyphs itself, so they should look the same in every font).
- [ ] **Rounded in kitty, under tmux over ssh:** with only kitty clients attached to the session, `auto` is rounded too. Attach a second client from another terminal (or through mosh): on the next focus change, faro switches to bars; detach it and refocus: rounded again.
- [ ] **Through mosh:** `auto` draws bars (mosh hides the terminal). With `bubble_style = "rounded"` the rounded shapes show and stay aligned while scrolling.
- [ ] **Bars:** `bubble_style = "bar"`: others' bubbles have a heavy bar on their left edge in the sender's colour (the same as their name in groups; one colour per person in direct chats), yours a bar on their right edge in the theme's primary colour. The box keeps its fill; text starts just after the bar. Say if the text feels too close to the bar.
- [ ] **Light and dark:** `faro-dark`, `faro-light` and one OpenCode theme (e.g. `nord`), in both styles: caps, edges and bars are visible and look intentional on the pane background.
- [ ] **`system` theme:** Theme › system: bars whatever the style, with a blank line between bubbles.
- [ ] **Blank lines:** consecutive bubbles are separated by a blank line in both styles; pills don't touch.
- [ ] **Selection:** select a message (`Tab` to the messages, `k`) in both styles: the selected bubble is one clean tinted block (no caps or edge glyphs left half-coloured); in bar style the bar keeps its colour.
- [ ] **Reactions:** reactions sit under the bubble (under the bottom edge for taller rounded ones).
- [ ] **Palette and file:** choosing a style writes `bubble_style = "…"` to the config; editing the file applies it live ("Settings reloaded").
- [ ] **Old setting:** a config with `bubble_corners = "square"` (from D56) draws bars and the footer says to write `bubble_style = "bar"`.
- [ ] **Narrow pane:** shrink the pane to about 40 columns: bubbles stay intact in both styles, edges as wide as the bubble.

## No chat open (D60)

- [ ] **Startup:** faro starts with no conversation open: the message pane shows the logo (D61), the list has the focus and highlights the chat you had open last (a plain highlight, the name not in the accent colour). Its unread count is unchanged.
- [ ] **Browsing doesn't read:** `j`/`k` (and `Alt+J/K` from anywhere) move the highlight; nothing opens, unread counts stay. `m`, `p`, `h`, `Space` act on the highlighted chat. `Enter` or a click opens it; only then does its unread count clear.
- [ ] **Esc steps back:** in a chat, write a draft, press `r` on a message to reply, then `Esc` repeatedly: the reply bar goes, then (from the list or messages) focus returns to the input, then the chat closes and the logo comes back with the list focused on that chat. Reopen it: the draft is there. The footer shows `esc close` while writing.
- [ ] **Incoming while closed:** with nothing open, new messages (the demo sends them) raise unread counts and ring the bell (if on); nothing opens by itself, and the other phone (M7) shows them unread.
- [ ] **Hidden list:** hide the list (`Alt+S`), then `Esc` out of the chat: the list comes back, focused.

## The logo screen (D61)

- [ ] **Sizes:** with no chat open, resize the terminal (inside tmux) through roughly 200×50, 130×24 (lighthouse and wordmark side by side), 100×32 (stacked, big wordmark), 100×26 (stacked, small wordmark or the small lighthouse), 80×20 (small lighthouse with "faro" and the tagline beside it) and 60×12 (just "faro"). Each is centred, nothing is cut or wraps, the hints under it are readable and their keys line up.
- [ ] **It looks like the prototype:** compare with `python3 tools/logos.py anim faro` in the same terminal: red and white stripes, the lamp glowing as the beam sweeps, waves rolling, stars twinkling.
- [ ] **Smooth, and only when needed:** the beam turns smoothly (about 10 frames a second) directly in kitty, in tmux, over SSH and over mosh (mosh may drop frames; it shouldn't smear or leave stray dots). Open a chat: the animation stops (`top` shows faro idle). Switch to another tmux window or app so the terminal loses focus: it stands still and resumes when you come back.
- [ ] **CPU:** in a release build with the demo (`faro demo --activity 0`), `top` shows faro's CPU with the logo moving (a few percent at most) and close to zero with it still (`reduce_motion`, unfocused, or a chat open).
- [ ] **Reduce motion:** `Ctrl+P`, `:`, `Reduce motion` → `Enter`: the logo stops at once and `reduce_motion = true` is written to the config; flip it back and it moves again. Editing the file by hand does the same live.
- [ ] **Light theme:** with `faro-light` (and an OpenCode light theme such as `github-light`) the lighthouse has grey and red stripes, an amber lamp and beam, no stars, and the wordmark's left edge is clearly visible.
- [ ] **256 and 16 colours:** `Settings › Colours` → 256: the logo keeps its look in approximated colours. → 16: only the small lighthouse with "faro" is drawn, in your terminal's own colours (red, yellow, default text), and nothing animates. Also try the `system` theme at truecolor: the same small lighthouse.
- [ ] **No glitches beside another pane:** split the tmux window with another pane next to faro and leave the logo animating for a minute, also while typing in the other pane: no stray characters, nothing shifts in either pane, the border stays straight.
- [ ] **Empty and loading:** with a fresh `--data-dir` the logo shows "Loading…" briefly; with no conversations at all it says "No conversations yet" and hints only the palette and keybindings.

## Setting previews (D59)

- [ ] **Bubble style:** `Ctrl+P`, `:bubble`, `Enter`: the list opens on the style in use and nothing changes. `↓`/`↑` redraw the bubbles behind the palette in each style straight away; `Esc` puts the old style back and the config file is unchanged; `Enter` keeps the selected one, closes the palette and writes `bubble_style`.
- [ ] **Layout and colours:** the same with `:layout` (bubbles ↔ IRC behind the palette) and `:colours` (256 and 16 visibly change the colours; 16 draws `system`). `←` back to the settings list also puts the value in use back.
- [ ] **Footer:** in those lists (and in Themes) the footer says `↑↓ preview · enter use it · ← back · esc cancel`.
- [ ] **No flicker or leftovers:** move quickly through the values a few times: no stray characters or misaligned borders after each redraw (if any, say which setting).

## M5: configuration (D48)

Use a scratch config to keep your real one clean: `faro demo --config /tmp/faro-test.toml` (or try the real `~/.config/faro/config.toml`, which faro creates on first run).

- [ ] **First run:** the file is created with every setting commented out, each with a one-line explanation, then every default key binding per context. It reads well in your editor; nothing in it looks wrong or misleading.
- [ ] **Live edit:** with faro running, uncomment `layout = "bubbles"` and change it to `"irc"`, save: within about half a second the layout changes and the footer says "Settings reloaded". Works with your editor's normal save (vim/neovim write via a temporary file and rename; check that's picked up).
- [ ] **Bad value:** set `layout = "bubble"` and save: the footer shows a red "Config: messages.layout: expected … keeping …" and the layout doesn't change. Fix it: "Settings reloaded".
- [ ] **Broken file:** delete a closing quote and save: a red "Config: line N: …" and nothing changes. Fix it again.
- [ ] **Mouse off:** palette (`Ctrl+P`) → `:` Mouse (`Enter` flips it off), or `[mouse] enabled = false`: clicks and wheel no longer reach faro, and you can select text with the mouse in kitty and in tmux (tmux's own mouse mode decides there). `Enter` on Mouse again brings it back. Check the terminal is left in a sane state after quitting either way.
- [ ] **Palette toggles keep your comments:** add a comment of your own to the file, then palette → `:` Message layout › IRC and `:` Allowlist mode (`Enter` flips it on): only those lines change in the file (open it), your comment is still there, and no "Settings reloaded" appears for faro's own write.
- [ ] **Key binding:** add `"f2" = "palette.open"` under `[keybindings.global]`, save: `F2` opens the palette (check tmux passes F2 through). A typo in an action name shows a red notice and the rest still works.
- [ ] **Emoji setting:** under mosh, `:` Emoji › full / compatible / auto switch immediately (auto re-detects mosh). With `--emoji full` on the command line, the palette marks emoji as decided by `--emoji` and choosing one only saves it.
- [ ] **Migration:** with a data dir from before M5 where you had switched to IRC or turned on allowlist mode, the first M5 start writes `layout = "irc"` / `allowlist = true` into the config file (uncommenting the template line), and the mode is as you left it.
- [ ] **Symlinked config:** if your config is a symlink into a dotfiles repo, a palette toggle edits the target and the link stays a link.

## M6: notifications (D49)

Run `faro demo --no-faults --config /tmp/faro-test.toml` in a tmux window (a demo message every few seconds), then switch to another window.

- [ ] **Bell under tmux:** a message in a background conversation marks faro's window with tmux's bell flag in the status line (`monitor-bell` is on by default; `bell-action` decides whether tmux passes it on). In kitty without tmux, the bell is whatever kitty does (visual or audible, `enable_audio_bell`).
- [ ] **No bell for what you're reading:** with faro focused, at the bottom of a conversation, messages arriving there don't ring; scroll up (or switch to another tmux window, with `focus-events on`) and they do.
- [ ] **Not too often:** with `faro demo --activity 50` (a flood), the bell rings at most every 2 seconds, not on every message.
- [ ] **Muted / archived:** mute a busy conversation (`m`) or archive it (`a`): its messages no longer ring. `[notifications] bell = false` silences everything.
- [ ] **Window title:** the tmux pane title (`tmux display -p '#{pane_title}'`, or `set -g set-titles on` to see it in kitty's title bar) reads `faro (N)` with the footer's unread count, and `faro` when everything is read. Directly in kitty, the window/tab title does the same. After quitting (and after `:` Notifications › Unread count in the window title › off, or `title = false`), your previous title is back.
- [ ] **Mentions only:** `@` on a conversation in the sidebar (or its menu, or the palette) shows "Notifying for mentions only", dims it in the list like a muted one, and the info panel (`Alt+I`) says "Mentions only". Its messages no longer ring or count in the title, except that a message mentioning you still rings (D72; in the demo, some group messages mention you as `@You`). `@` again goes back to every message.

- [ ] **Do not disturb (D53):** `Alt+N` (check it reaches faro under tmux and, on macOS, with Option as Alt): a notice says the bell is off, the footer shows `bell off` in orange after "connected", background messages no longer ring, and the config file now has `bell = false` under `[notifications]`. `Alt+N` again: the marker goes and the bell rings again. Same from the palette (`>disturb`). Restart with the bell off: the marker is back.

## M8: themes and colours (D51)

Switch with the palette (`Ctrl+P` › Themes) or `theme = "…"` in the config; colours with `:` Colours or `[ui] colors = "…"`.

- [ ] **Each theme in kitty, directly and under tmux:** `faro-dark`, `faro-dusk`, `faro-light`. Everything is readable: message text, times and ticks (muted), the selected sidebar row, the palette's selected row, menus, the "↓ N new messages" badge, both bubble colours (distinct from each other and from the background), sender names in a group. Nothing looks out of place in the light theme (e.g. a dark block left over from the dark theme).
- [ ] **system theme:** Themes › system in a dark and in a light kitty colour scheme: faro uses the terminal's background and text colours; the selected sidebar/palette/menu row and the selected message are in reverse video; muted text is dim; bubbles have no fill (own messages on the right, others on the left). Readable in both schemes.
- [ ] **256-colour fallback, detected:** outside tmux, `TERM=xterm-256color COLORTERM= faro demo …`: `:` Colours says "auto (256 colours detected)"; the theme looks close to the truecolor one (greys may be a step off), and the bubbles, selection and input box are still distinct from the background.
- [ ] **Plain tmux:** in `tmux -f /dev/null` (no `terminal-features RGB`) faro sends truecolor and tmux rounds it to 256 colours itself: it should look like the previous check, not garbled.
- [ ] **macOS Terminal.app** (no truecolor before macOS 26): detected as 256 colours (`TERM_PROGRAM=Apple_Terminal`), and looks right.
- [ ] **Forced depths:** Colours › truecolor in a 256-colour terminal shows what happens when the guess is overridden wrongly (garbled or approximated colours, terminal-dependent); Colours › 16 switches to the system theme whatever theme is set; Colours › auto goes back.
- [ ] **Live:** editing `theme` in the config file while faro runs switches the theme within about half a second; a misspelt name shows a warning pointing to `Ctrl+P › Themes` and keeps `faro-dark`.

## Themes: OpenCode's, your own, live preview (D54)

- [ ] **Preview:** `Ctrl+P` › Themes starts on the theme in use (marked `●`). `↓`/`↑` and the wheel redraw the whole UI (sidebar, messages, bubbles, footer, the palette itself) in the selected theme at once; typing `nord` previews the best match. `Esc` puts the configured theme back; so do `←` / `Backspace` (up to the root) and a click outside. `Enter` keeps it: a notice says `Theme: …`, the config file gets `theme = "…"`, and reopening Themes starts on it. Footer while there: `↑↓ preview · enter use it · ← back · esc cancel`.
- [ ] **OpenCode themes in kitty, directly and under tmux:** spot-check `tokyonight`, `catppuccin`, `gruvbox`, `nord`, `dracula`, `solarized`, `github-light`, `catppuccin-light`, `lucent-orng` (transparent upstream: drawn on black here) and `vesper-light`. Each should look like itself (compare with OpenCode if it's at hand) and stay usable: text, times (muted), the selected row, the palette, unread badges, both bubbles distinct from each other and from the background, sender names in a group chat distinguishable. Note any theme that looks wrong.
- [ ] **256 colours:** a few of those with `[ui] colors = "256"`: close to truecolor; bubbles, selection and the input box still distinct.
- [ ] **Your own theme:** copy `crates/faro-app/themes/opencode/nord.json` to `~/.config/faro/themes/mynord.json` while faro runs: a notice says "Themes reloaded" and `mynord` (and `mynord-light`) appear under Themes, labelled "your file". Choose it, then change its `background` in the file and save: the background changes within about half a second, without touching the palette.
- [ ] **A broken theme file:** save `~/.config/faro/themes/broken.json` with `{`: a warning names the file and says what's wrong; the other themes still work. Restart faro: the same warning shows at startup. Remove the file.
- [ ] **Replacing a built-in theme:** a file named `nord.json` in the themes directory replaces OpenCode's `nord` (one `nord` listed, labelled "your file"); one named `system.json` is refused with a warning.

## Mixed bubbles (D66)

- [ ] `Ctrl+P` › Settings › Bubble style › mixed (previews while moving): your bubbles have the bar on the right and round on the left; others' the bar on the left and round on the right. Taller bubbles have square corners on the bar's side, and the bar looks continuous down the text rows. Check in kitty direct and through tmux, a dark and a light theme, and with a message selected (a plain tinted block).

## Allowlist guard (D62)

- [ ] `faro demo --allowlist <file>` with a missing file, or with `people = ["someone"]`: faro exits at once with an error naming the file and the problem.
- [ ] With an empty list (`people = []` and `groups = []`): no conversations show up in the demo. The log says `allowlist guard on … people=0 groups=0` and counts dropped events, never names or text.
- [x] With a real account (M7): a message from someone off the list never appears. Sending to an allowed chat works.

## M7: the Signal backend (D63)

- [x] Contacts (D68), personal account: a minute after starting, `Ctrl+P` › Chats lists your Signal contacts (no restart needed; an iPhone answers only once Signal is opened on it); the log says "asked the phone for its contacts" and "contacts synced from the phone".
- [x] `--no-allowlist` (D67), on your own account: faro starts, the footer says `no allowlist`, and every chat shows up as messages arrive. Without either flag faro refuses and names both.
- [x] No guard by default (D95): plain `faro` (no flags) starts on your own account, talks to everyone, and the footer shows no allowlist marker; `faro --no-allowlist` still works the same. On the test account, `--allowlist` adds a muted `allowlist` to the footer and the guard still drops others.

Use a separate data dir for the test account, e.g. `--data-dir ~/.local/share/faro-test`.

- [x] `faro link --data-dir …` shows a QR code that the phone scans at once (Signal › Settings › Linked devices › Link new device). The phone lists "faro (<host>)". faro prints the account's ID.
- [x] Running `faro link` again on the same data dir refuses and explains how to start over.
- [x] `faro ids --data-dir … --username <yours>` prints your ID and, after a message in the test group, the group's title and ID, plus an allowlist to copy.
- [x] ~~`faro --data-dir …` without `--allowlist` refuses to start.~~ Superseded by D95: it starts with no guard.
- [x] With the allowlist: the group and your direct chat appear, with names. A message from the phone shows up as outgoing. Messages, replies, reactions, edits and deletions work both ways. Typing indicators and receipts (✓✓, read) show.
- [x] A message from anyone else never appears.
- [x] Caught up (D64): quit faro, send a message to the group from the phone, run `faro ids` (it reads the queue), then start faro: the message is there, unread. Restarting again doesn't duplicate it or count it twice.
- [x] Names (D64): group members show their Signal profile names (in the sidebar, the palette's `Chats ›` and message senders), not the start of their ID.
- [x] The palette's `Chats ›` lists the allowed chats even before they have messages; choosing one opens it.
- [x] Same names (D65): two people with the same profile name show as "Name · xxxx" and "Name · yyyy" (the first 4 hex digits of their IDs) in the palette's `Chats ›`, the sidebar and as message senders.
- [x] Nicknames (D65): `Space` on a direct chat in the sidebar (in the palette, `Ctrl+P` › People) › "Set a nickname…", type a name, `Enter`: the name changes everywhere, the other person's tag goes away, and it survives a restart. Opening it again starts from the nickname; clearing the text (or "Remove the nickname") brings the profile name back. `Ctrl+P` › Commands › "Set a nickname…" lists everyone, group members too.
- [x] Read on the phone (D70): with faro running and a chat showing unread messages, open that chat on the phone: within a few seconds faro's count for it clears (sidebar, footer total, window title). With the chat open in faro but the terminal unfocused, the "new messages" rule above those messages goes too. Reading only part of a busy group on the phone leaves the newer messages unread.
- [x] Read in faro (D71): send a message to the test account from another phone or person, leave it unread on the test phone, then open the chat in faro (terminal focused, at the bottom): within a few seconds the test phone's unread badge for that chat clears. The sender still sees it as read (✓✓ filled).
- [x] Mentions (D72): in the test group, have someone mention you and someone else from their phone (type `@` and pick). In faro both show as `@Name` in bold accent, yours (`@You`) reversed, in IRC and in bubbles (`Ctrl+P` › `:` › Layout), never as a blank box; wrapped mentions keep their colour on the next line. `y` on the message copies the names as text. Set the group to "mentions only" (`@`), unfocus the terminal: a message mentioning you rings the bell, one mentioning only someone else doesn't. Mute the group: a mention of you no longer rings. Edit a message on the phone to add or remove a mention: faro follows.
- [x] Reaction removal (D73): react to a message in faro (`+`), check the phone shows it, then pick the same emoji again in faro: the reaction disappears on the phone (Android and iOS), not only in faro. Switching to another emoji replaces it on the phone.
- [ ] Wi-Fi off: the footer shows the connection dropping and coming back. Messages sent meanwhile arrive after reconnecting. *(Deferred by the owner, 2026-10-11: do it on the Mac mini.)*
- [x] Restarting keeps the history.

## M9: attachments and inline images (D75–D79)

### Explicit protocols (D84)

- [ ] In the demo (`faro demo --config /tmp/faro-d84.toml`), open `Ctrl+P › Settings › Inline images`: all six modes appear (`auto`, `kitty`, `sixel`, `iterm2`, `halfblocks`, `off`); Auto explains the result and fallback reason. Check the note remains readable at your terminal width.
- [ ] **Forced kitty fills its box (D136):** with `[media] inline_images = "kitty"` in kitty (directly, and through ssh + tmux), start faro: photos fill the box above their `📎` line edge to edge, and `v` shows the picture as large as the viewer allows. `logs/faro.log` has `terminal image protocol detected mode=Kitty … font_size=…` with your terminal's real cell size, not 10 × 20.
- [ ] **The client in the way is named (D137):** with faro in tmux and a second client attached through mosh (or from a non-kitty terminal), `Ctrl+P › Settings` shows Inline images as `auto (halfblocks: a mosh client is attached)` (or `another terminal is attached`); `Enter` on it shows a note naming that client's tty and `tmux detach-client -t <tty>`, on two lines if needed. With only kitty attached it reads `auto (kitty)`.
- [ ] **Pictures without a restart (D137):** with faro running in tmux on `auto` and half-blocks because of a second (mosh or non-kitty) client, detach that client (`tmux detach-client -t <tty>`), then resize or refocus the kitty window: within a moment photos turn into real pictures, `Settings › Inline images` reads `auto (kitty)`, and typing still works normally (no stray characters in the input).
- [ ] **Reattaching from another screen (D137):** start faro in tmux from one kitty (say the Mac mini's own screen), detach, and attach from another kitty with different cells (the MacBook's Retina screen, or a different font size): within a moment of attaching, photos are redrawn at the right size, filling their boxes, with no blank or junk cells where pictures should be. Same with `inline_images = "kitty"`.
- [ ] In kitty directly and through tmux, choose `kitty`, close the palette, and check crisp images and the `v` viewer. With a different terminal type attached to the same tmux server, Auto explains its half-block fallback but forced Kitty still works on the kitty client. Use `allow-passthrough on`. Check scrolling, resizing, palette/menu overlap and `Ctrl+L` after switching protocols.
- [ ] On compatible Sixel and iTerm2 terminals, repeat with their explicit protocols; verify image aspect ratio, scrolling and viewer. Incompatible protocols may show no image; switch to Auto or Halfblocks to recover.
- [ ] Cycle the setting with `←`/`→` in Settings, select it from the values page, and edit `[media] inline_images` externally: changes apply live, save/reload preserves comments, and a restart keeps the value. While the values page stays open, external changes update its note.
- [ ] Start with `off` or `halfblocks`, then choose Kitty: it works without restarting (estimated cell sizing). Return to Auto: the note explains restart is needed to query. Start with Auto in a compatible direct terminal, switch away and back: the startup result is reused.
- [ ] Auto still falls back through mosh, mixed/detached tmux and 256 colours, and disables images at 16 colours. Forced protocols remain selectable at 256/16 colours; the note explains compatibility/passthrough requirements and that mosh cannot carry graphics.

### Attachment checks (D75–D79)

- [ ] **Demo inline images:** run `faro demo` and open "Jim Halpert" (stapler in jello) or "Pam Beesly" (watercolour); Angela, Dwight, Kevin and Scranton Branch's pretzel day have photos too. The photo downloads in the background (`· downloading…` briefly) and renders inline above its `📎 stapler-jello.jpg · …` line, both in bubbles and in IRC layout (`Settings › Message layout`). Michael's Dundie scene has a trophy sticker (`[sticker] 🏆`): it renders as a compact inline image (at most 8 rows tall) without a `📎` line when inline images are on.
- [ ] **Protocols (kitty, tmux, mosh, settings):**
  - Directly in kitty and inside tmux (with `allow-passthrough` enabled automatically for the pane): `Settings › Inline images › auto` renders crisp kitty graphics (unicode placeholders) that scroll cleanly at the top and bottom of the message pane.
  - Through mosh, or with `Settings › Inline images › halfblocks`: images render as half-block cells (`▀`/`▄`) in truecolor (or nearest xterm-256 colours when `Settings › Colours › 256`).
  - With `Settings › Inline images › off` or `Settings › Colours › 16`: only the `📎 name · size` line is shown, no image box.
- [ ] **Overlays over images:** in kitty (direct or tmux), open `Ctrl+P` or a message action menu (`Enter`) so it overlaps an inline image: while the overlay is open, the image box cleanly drops to its `[image …]` placeholder with no bleed-through or garbled cells, and redraws the image as soon as the overlay closes.
- [ ] **Image viewer popup:** select a message with a downloaded image (`↑` or click) and press `v` (or `Enter` › *View*): a full-window popup displays the image scaled to fit, with the file name and dimensions in the title and `s save · y copy path · esc close` in the footer (`o open` too when running locally). `Esc` closes it.
- [ ] **Non-auto downloads and retry:** in the demo, find a text file attachment (Dwight's `emergency-protocol.txt · … · not downloaded (d)`, or Tanaka-san's `invoice-4471.txt`), select the message and press `d` (or `Enter` › *Download*): it downloads and the status suffix disappears. With `Settings › Auto-download › off`, incoming images wait for `d` too; with `all`, files download automatically as well.
- [ ] **Open, Save to Downloads, Copy path (SSH-aware):**
  - Select a downloaded attachment and press `s` (or `Enter` › *Save to Downloads*): the footer confirms `Saved to …/Downloads/…`; pressing `s` a second time saves `name (1).ext` without overwriting.
  - In the message menu (`Enter`), *Copy path* copies the local path via OSC 52.
  - When running locally, *Open* (`o` in the viewer or from the menu) opens the file in the system viewer (`open` / `xdg-open`). Over SSH, *Open* is omitted from the menu so it never opens on the remote machine.
- [ ] **Sending a file from the palette:** in an open chat, open `Ctrl+P` › *Send a file…*: browse folders with `↑`/`↓` and `Enter`, use `Backspace` on an empty filter to go up a folder, or type `~/` to jump to your home directory. Press `Enter` on a file: the palette closes and a `📎 filename · size  esc remove` bar appears above the input box. Press `Esc` once to remove the staged file (leaving any reply bar intact), or stage it again and press `Enter` (with or without a text caption) to send. The sent message echoes immediately (and renders inline if it's an image).
- [ ] **Sending a file by pasting a path:** drag a file into the terminal (or paste `/path/to/file.png` into the input box): instead of inserting the path text, faro stages the file in the attachment bar above the input. Pasting ordinary text or a non-existent path inserts the text as usual.
- [ ] **Real Signal account (with `--allowlist` on the test account, or `--no-allowlist` on personal):**
  - Send a photo, a sticker, and a document from a phone to faro: the photo and sticker download into `<data dir>/attachments/` (`0600`) and render inline; the document downloads on `d` and saves with `s`.
  - Send an image and a document from faro (with and without a caption): both arrive on the phone with their filename, content type, dimensions, and caption intact.

## M10: voice notes and transcription (D80–D82)

- [ ] **Demo voice notes & waveform:** run `faro demo` and open "Michael Scott" (welcome voice note) or "Andy Bernard" (a cappella): voice note messages auto-download (`· downloading…` briefly) and render as `▶ 0:03 ▁▃▆█▅▂▃▁… · … KB` in both bubbles and IRC layouts (`Settings › Message layout`).
- [ ] **Local playback and live progress (`x` / `v`):**
  - When running locally (not over SSH or mosh), select a downloaded voice note (`↑` or click) and press `x` (or `v`, or `Enter` › *Play*): audio plays through the system player (`afplay` on macOS, `mpv`/`ffplay`/`pw-play`/`paplay`/`aplay` on Linux, or `[voice] player` in `config.toml`).
  - While playing, the row shows `■ 0:01 / 0:04 … · playing`, advancing every second and colouring the played portion of the 16-bar waveform in the theme's accent colour.
  - Pressing `x` (or `Enter` › *Stop*) stops playback immediately; starting another voice note stops the first.
- [ ] **SSH and mosh playback guard:** over SSH (`SSH_CONNECTION` / `SSH_TTY`) or mosh, pressing `x` on a voice note does not play audio on the remote host; instead it shows a warning notice pointing to `s` (*Save to Downloads*) and *Copy path* (OSC 52), and the message menu omits *Play*.
- [x] **Opt-in local Whisper transcription (`[voice] transcribe = "local"`):** (owner, 2026-10-19, Mac mini with OpenAI Whisper: transcripts of real voice notes, the *Voice notes* settings and their navigation, *Auto-transcribe* on and off, D145.)
  - `Ctrl+P` › `:` › *Voice notes* › *Transcription* › `local` (or `transcribe = "local"` under `[voice]` in `config.toml`).
  - Without Whisper installed: the *Transcription* row reads `local · whisper not found`, *Command* reads `whisper · not found`, and *Transcription*'s values show how to install it. Install it (`brew install openai-whisper`), reopen the settings: the warning is gone.
  - *Model* lists tiny, base, small (in use), medium, turbo with sizes, and *Custom…*; *Endpoint* and *Remote model* are dimmed (`remote only`); *Auto-transcribe notes up to* is dimmed until *Auto-transcribe* is on. With `whisper-cli`, *Custom…* under *Model* takes a model file path and saves it.
  - Select a voice note and press `t` (or `Enter` › *Transcribe*): the row shows `· transcribing…` (and `❝transcribing…` beneath it) without blocking the UI, then `❝<text>❞ [local]`: no space after `❝`, one paragraph (no `�` or diamonds where Whisper started a new segment). Restart faro: the transcript is persisted in SQLite and still shown.
  - With *Auto-transcribe* off (the default), a new voice note in the open chat is not transcribed until `t`; with it on, notes up to the limit are transcribed as they arrive (D145).
  - Press `y` (*Copy*) or `r` (*Reply*) on a transcribed voice note: the transcript is included in the copied text and reply quote.
- [ ] **Opt-in remote Whisper transcription, consent popup & per-conversation permission (`[voice] transcribe = "remote"`):** *Pending: the owner has no API account yet.*
  - Put `transcribe_api_key = "sk-..."` under `[voice]` in `config.toml`: faro rejects it with a footer warning that API keys must come from `$FARO_TRANSCRIBE_API_KEY`, `$OPENAI_API_KEY`, or the OS keychain (`security` on macOS, `secret-tool` on Linux).
  - Choose `Ctrl+P` › `:` › *Voice notes* › *Transcription* › `remote`: a modal consent popup explains that remote transcription sends people's voice recordings to `<transcribe_url>/audio/transcriptions` and requires enabling per conversation. `Esc` cancels and leaves transcription as it was; `Enter` on *I understand — enable remote transcription* records consent and sets `transcribe = "remote"`.
  - In a conversation where remote transcription has not yet been allowed, press `t` on a voice note: faro asks for confirmation (or toggle *Allow remote voice transcription* from the conversation menu `Space` or `Ctrl+P` › `>`). Once allowed for that chat, `t` (and, with *Auto-transcribe* on, incoming voice notes ≤ `transcribe_max_secs`) transcribe in the background and show `❝<text>❞ [remote]`. *Endpoint* offers OpenAI and Groq; choosing Groq switches *Remote model* to `whisper-large-v3-turbo`. Disallowing it in the conversation menu stops sending that chat's voice notes.
- [ ] **Real Signal account:** send a voice note from a phone to faro: it arrives with `voice_note = true`, auto-downloads into `<data dir>/attachments/` (`0600`), extracts its duration and 16-bar waveform (via `ffmpeg` for AAC/M4A or Opus), plays locally with `x`, and transcribes when `t` is pressed.

## M12: UX, messaging, search and polish (D83)

- [ ] **Edit & delete own messages (`e` / `D`):**
  - Select one of your own sent messages (`↑` in the input) and press `e` (or `Enter` › *Edit*): an `✎ Editing message · esc cancel` bar appears above the input with the message's text loaded. Edit the text and press `Enter`: the message updates in place with `(edited)` and syncs to linked devices/recipients.
  - Select one of your own sent messages and press `D` (or `Enter` › *Delete for everyone*): a confirmation popup asks `Delete this message for everyone? (enter/y confirm · esc/n cancel)`. Press `y` or `Enter`: the message becomes `[message deleted]` locally and on recipients' devices.
- [ ] **Sending `@mentions` with `@` autocomplete:**
  - In a group chat (or direct chat), type `@` followed by a letter (e.g. `@a`): a compact completion popup appears above the input listing matching participants. Use `↑`/`↓` and `Tab` or `Enter` to insert `@Name `; send the message and verify it renders as a bold accent `@Name` pill and notifies the mentioned recipient on Signal.
- [ ] **Delivery receipts (`✓` / `✓✓`) and Message Info (`i`):**
  - Send a message: it transitions from `◌` (sending) to `✓` (sent), dim `✓✓` (delivered), and accent-coloured `✓✓` (read).
  - Select any message and press `i` (or `Enter` › *Message info*): a popup displays the sender, sent/edited timestamps, attachment metadata, and (for outgoing messages) per-recipient `✓✓ read` / `✓✓ delivered` timestamps.
- [ ] **Command palette (`Ctrl+P`) `←`/`→` cycling & multi-edit:**
  - Open `Ctrl+P` › `Settings` (or `Ctrl+P` then `:`): with the query empty, press `←` or `→` on any setting row (such as *Message layout*, *Bubble style*, *Message density*, *Timestamps*, *Bell*, *Allowlist mode*) to cycle its value in place. Verify the UI behind the palette updates live and `config.toml` is updated while `Settings ›` stays open.
  - Press `Enter` on a multi-choice setting (e.g. *Bubble style*) to open its sub-menu, then press `Enter` on a value: it applies and returns to `Settings ›` (instead of closing the palette).
  - Open `Ctrl+P` › `Themes` and press `Enter` on several themes in a row: each theme applies and updates the `●` radio indicator while `Themes ›` stays open (`Esc` or `←` exits).
- [ ] **OSC 99 / 777 & native desktop notifications:**
  - Set `[notifications] desktop = "auto"` (or `"osc"`) and `privacy = "sender"` (or `"preview"` / `"none"`). Unfocus the terminal window (or switch to another tmux window with `set -g allow-passthrough on`) while a message arrives in a notifying chat: verify your desktop environment shows the notification with the configured privacy level.
- [ ] **Full-text message & transcript search (`/` or `Ctrl+F`) and Jump to Unread (`u`):**
  - Press `Ctrl+F` (from any pane) or `/` (in the message pane, or at the `Ctrl+P` root): `Search` opens scoped to the current chat (with a top row to toggle *Search all conversations…*). Type a word from an older message or a voice-note transcript: matching messages appear with sender and snippet; pressing `Enter` jumps to and selects that message in context.
  - Open a conversation with unread messages (`── new messages ──` divider), scroll away, and press `u` in the message pane (or *Jump to unread* in `Ctrl+P`): the view scrolls to and selects the first unread message.
- [ ] **Message density (`comfortable` / `compact`) and timestamps (`absolute` / `relative` / `off`):**
  - In `Ctrl+P` › `Settings`, cycle *Message density* to `compact`: consecutive bubbles pack without blank separator lines.
  - Cycle *Timestamps* between `absolute` (`HH:MM`), `relative` (`now`, `5m`, `2h`, `3d`), and `off` (hidden on unselected messages, still shown on the selected message).
- [ ] **Emoji `:shortcode:` autocomplete and searchable reaction picker (`+`):**
  - In the input box, type `:thu` or `:fir`: a `:shortcode:` popup appears above the input (`👍 :thumbsup:`, `🔥 :fire:`); press `Tab` or `Enter` to insert the emoji.
  - Select a message and press `+` to open the reaction picker, then press `/` (or start typing letters like `rocket`): the picker switches to full shortcode search; press `Enter` to react with `🚀`.
- [ ] **Forward message (`f`):**
  - Select a message (with text and/or a downloaded attachment) and press `f` (or `Enter` › *Forward…*): the palette opens `Forward to`; pick a destination conversation and press `Enter` to switch to that chat and send the forwarded copy.
- [ ] **Shared links & media in Info sidebar (`Alt+I`) and palette:**
  - In a conversation with attachments and URLs, press `Alt+I`: the right-hand `Info` sidebar lists up to 5 recent items under `Files & media` and `Links`.
  - Open `Ctrl+P` › `Commands` › *Links & files in this chat…*: browse or filter all shared attachments and URLs in the loaded history and press `Enter` to view/open/play/download an attachment or open/copy a URL.

## Demo: isolation and the Office cast (D87, D88)

`faro demo` keeps its data in `$TMPDIR/faro-demo-<uid>` (or `/tmp/…`) and shares only your config file.

- [ ] **Marked as a demo:** the footer shows `· demo` after the connection status; the window/tab title says `faro demo`, and `faro demo (N)` with unread messages (tmux `set -g set-titles on`, kitty tab); with nothing open, the logo screen says "demo · fake contacts, nothing is sent" above the key hints, at every logo size.
- [ ] **Kept between runs:** quit and rerun `faro demo`: the same chats, drafts, pins and `! not sent` messages come back. `faro demo --fresh` starts over.
- [ ] **Real data untouched:** with `FARO_DATA_DIR` set to the test account's data dir, `faro demo` starts normally, the test account's `faro.db` keeps its modification time, and the log says `FARO_DATA_DIR` was ignored. Likewise an exported `FARO_ALLOWLIST` doesn't empty the demo.
- [ ] **Refusals:** `faro demo --data-dir X` and `faro demo --no-allowlist` stop with a clear message; `faro --data-dir $TMPDIR/faro-demo-$(id -u) --no-allowlist` stops ("is a demo directory"); `faro --data-dir $TMPDIR/faro-demo-$(id -u)/x link` stops too ("is inside a demo directory"); `faro demo --dir ~/some-nonempty-dir` stops and deletes nothing, with or without `--fresh`.
- [ ] **macOS:** the default demo dir is under `$TMPDIR` (`/var/folders/…`) and the checks above behave the same.
- [ ] **The cast reads like real chats:** open a few direct chats (Michael Scott, Dwight, Jim Halpert, Kelly Kapoor 💁🏽‍♀️, Creed, who shows as a phone number) and the groups (Scranton Branch 📄, Party Planning Committee – OFFICIAL – do NOT add Michael 🚫🎉, Finer Things Club 🍷): conversations make sense in order, each character sounds like themselves, and live activity continues scenes instead of mixing random lines. You are "the temp"; mentions of you show as `@You`.
- [ ] **Long names:** "Dwight K. Schrute III, Assistant (to the) Regional Manager" and the Party Planning title are cut cleanly in the sidebar, the header and the palette.
- [ ] **Other scripts:** "Mariam · Cairo office supplies" (Arabic, right to left, with `PO-4471` and Arabic-Indic digits), "Tanaka-san 🇯🇵 · supplier" (Japanese, double-width characters and full-width punctuation) and "Kelly's mom" (Hindi): bubbles keep their right edge and the borders stay straight; note how your terminal orders the Arabic text.
- [ ] **Your own actions:** in the backlog you (the temp) sometimes reacted from "the phone": those reactions show as yours. Michael's deleted message (a roast draft meant for Toby) shows as deleted. Kelly's name in the sidebar changes now and then (profile changes).
- [ ] **Replies in character:** send a message to Dwight, Stanley or a group: when someone answers, it's in that character's voice; a quiet contact (e.g. "Hank (security desk)") answers briefly.

## Clipboard images (D89–D91)

In kitty, with an image copied on the machine you type on (e.g. *Copy Image* in a browser). Run `faro demo` in each setup: kitty directly, kitty → SSH, kitty → SSH → tmux (`allow-passthrough on`).

- [x] **Paste:** open a chat and press `Ctrl+V`. The footer says "Waiting for kitty…", kitty asks for permission; allow. The bar above the input shows `📎 clipboard-….png · W×H · size  ctrl+o view ·  esc remove` and nothing is sent.
- [x] **Look before sending:** `Ctrl+O` shows the image full size with "Not sent yet"; `Esc` closes it and the bar is still there. Type a caption, `Enter`: it's sent with the caption; the demo shows it like any sent photo.
- [x] **Typing works right after:** after each paste (allowed, denied, or no image), keys go to the input as usual, with no stray characters.
- [x] **Deny:** `Ctrl+V`, deny in kitty: "Clipboard access denied in kitty", nothing staged.
- [x] **Allow all:** choose kitty's "Always" (allow all) option once; the next `Ctrl+V` stages the image with no prompt, and still doesn't send it. After restarting faro, kitty asks again.
- [x] **No image:** copy some text, `Ctrl+V`: "No image on the clipboard".
- [x] **Too large:** an image over 25 MB: "Image too large (over 25.0 MB)", and typing works afterwards. On a Mac: `sips -z 10000 10000 <photo> --out /tmp/big.png` (check it's over 25 MB), then `osascript -e 'set the clipboard to (read (POSIX file "/tmp/big.png") as «class PNGf»)'`. Copying a TIFF from Preview doesn't work for this: macOS hands faro a PNG made on the spot (faro asks for PNG/JPEG/GIF/WebP), which can be well under the limit.
- [ ] **Two kitty windows attached** to the same tmux session (as on the Mac mini): `Ctrl+V` in one stages the image from that machine's clipboard; the other screen may show a kitty prompt. Answering it later (allow or deny) changes nothing in faro and types nothing.
- [x] **Late answer:** `Ctrl+V` and leave kitty's prompt unanswered for over 2 minutes. The prompt covers faro, so you won't see "No answer from kitty…" until it's gone. Then allow: nothing is staged, nothing is typed into faro, and keys keep working. (A demo fault notice may replace the footer meanwhile; use `faro demo --no-faults` to avoid it.)
- [x] **Elsewhere:** in a terminal that isn't kitty, `Ctrl+V` says "Pasting images needs kitty" at once. *(Superseded by D150: see "Clipboard images beyond kitty" below.)*
- [x] **Over mosh:** from kitty through mosh, `Ctrl+V` says "Pasting images doesn't work over mosh".
- [x] **No leftovers:** after sending a pasted image, `ls <data dir>/attachments/clipboard-*` finds nothing (the sent copy has the message's name); paste one, remove it with `Esc`, restart faro: it's gone too.
- [x] **Esc after a paste:** a lone `Esc` still dismisses things normally (it can be held back for up to 50 ms after the first paste; that shouldn't be noticeable).

## Clipboard images beyond kitty (D150)

`faro demo --no-faults`, a chat open, an image copied on the machine you type on. The footer says "Reading the clipboard…" first in every case. Ghostty's own version: `ghostty +version`.

- [ ] **Ghostty nightly (tip) on macOS, directly:** `Ctrl+V`: the footer says "Waiting for Ghostty… allow the clipboard prompt" and Ghostty shows its clipboard window with a preview of the image; allow. The image is staged (`📎 clipboard-….png …`) and not sent. Deny instead: "Clipboard access denied". Tick Ghostty's "remember" option once: the next `Ctrl+V` stages with no window; after restarting faro, Ghostty asks again.
- [ ] **Ghostty nightly → SSH → tmux** (`allow-passthrough on`): the same, with faro on the other machine. Also with Ghostty's ssh wrapper giving `TERM=xterm-256color` on the server: it still works (faro asks the terminal; the footer then says "Waiting for the terminal…").
- [ ] **Ghostty 1.3.1 on macOS, faro on the same Mac:** `Ctrl+V` stages the image at once with no window (faro reads the Mac's clipboard itself). Note whether macOS shows its own "allow paste" alert for `osascript`, and say what it looks like.
- [ ] **Ghostty on Linux (or any terminal), faro on the same machine:** under Wayland with `wl-clipboard` installed, `Ctrl+V` stages the image at once; under X11 with `xclip`, the same. Without either: "Install wl-clipboard (or xclip) to paste images".
- [ ] **Over SSH in a terminal that can't share its clipboard** (Ghostty 1.3.1, Terminal.app, GNOME Terminal…): "Pasting images over SSH needs kitty or a newer Ghostty", at once, and typing works afterwards. Nothing from the server's own clipboard is read.
- [ ] **Off switch:** `Ctrl+P` › Settings › Media › Paste from the system clipboard off: in Ghostty 1.3.1 locally `Ctrl+V` now says "This terminal can't paste images (Settings › Paste from the system clipboard is off)". On again: it works again. `config.toml` has `paste_from_system = false` / `true` under `[media]`.
- [ ] **Text only on the clipboard:** with the system clipboard path, copy some text and `Ctrl+V`: "No image on the clipboard", and the text isn't pasted anywhere.
- [ ] **TIFF:** on a Mac, copy an image from an app that offers only TIFF (or `osascript -e 'set the clipboard to (read (POSIX file "/tmp/x.tiff") as TIFF picture)'`), `Ctrl+V` (in kitty, Ghostty nightly, or locally in any terminal): a `clipboard-….png` is staged with the right size, and sends as a PNG.
- [ ] **kitty unchanged:** every item in "Clipboard images" above still behaves the same in kitty (the footer now says "Waiting for kitty…" only once kitty is about to prompt).

## Bubble shapes (D98)

In kitty (directly and inside tmux), `faro demo`, `Ctrl+P` › Settings › Bubble style › `rounded`.

- [ ] **Taller bubbles:** round quarter-circle corners, thin edges above and below, no diagonal corners and no boxes. Zoom in (`cmd+=`): corners join the edges and sides without visible steps. One-line bubbles are still capsules.
- [ ] **Padding:** Settings › Bubble padding off: the text moves next to the rounded sides of taller bubbles (B); on again: one blank cell (B+).
- [ ] **Compact runs:** Settings › Message density › `compact`. Several messages in a row from one person (send a few yourself, or watch a demo chat): they touch, one edge runs down the aligned side, rounded only at the top and bottom of the run; on the other side each step has round outward corners. Messages from someone else, or after a reaction row, start a new run with a blank line before it. In a group, two people's runs never merge.
- [ ] **Matched widths:** in a compact run, two or three short messages of nearly the same length (e.g. `ok`, `ok!`, `okay`) line up as one block; Settings › Match bubble widths off: each keeps its own width again.
- [ ] **No dents (D101):** in a compact run, send a long message, a short one, then a longer one: the short one is padded to the first one's width, so the ragged side steps only outward; with several short messages between long ones, all are filled. Match bubble widths off: the notches come back.
- [ ] **Selection:** select a bubble in a compact run (`↑`/`↓` in the message pane): its rows are a clean tinted block; neighbours' edges reappear when you move on.
- [ ] **Mixed:** Bubble style › `mixed`: the bar side is square and continuous down a compact run; the inner side is rounded as above.
- [ ] **Older kitty or another terminal:** with `rounded` forced, missing glyphs show as boxes (expected); `auto` there draws bars.

## Defaults and the Bubbles section (D99)

- [ ] **Defaults:** with a fresh config (`faro demo --config /tmp/faro-new.toml`): compact density and relative times (`now`, `5m`, `2h`); the written template says `# density = "compact"` and `# timestamps = "relative"`.
- [ ] **Sections:** `Ctrl+P` › Settings: `Appearance` (Colours, Emoji, Reduce motion), `Messages` (Message layout, Timestamps), `Bubbles` (Bubble style, Bubble padding, Match bubble widths, Message density).
- [ ] **IRC layout:** switch Message layout to IRC: the four Bubbles rows turn dim and say "bubbles layout only"; arrows, PageUp/PageDown, the wheel and clicks skip them; typing `padding` still finds the row, and Enter does nothing. Back to bubbles: they work again.

## Reset a setting (D100)

- [ ] `Ctrl+P` › Settings: settings you changed show `*` before their value. On one of them, `Ctrl+R`: it goes back to its default at once (e.g. Timestamps → relative), the `*` goes, the footer says "… back to its default (…)", and `config.toml` now has the default written out (`timestamps = "relative"`, not commented). `Ctrl+R` again: "already at its default". The footer lists `ctrl+r default`.

## Links on one line (D102)

- [ ] In a chat, send `see https://github.com/harababurel/faro/blob/main/docs/DECISIONS.md` and a few words around it: the link sits whole on its own line (never broken at `/`), in both bubble and IRC layouts; clicking it in kitty opens the whole URL. A link longer than a normal bubble makes that bubble wider (up to the pane width); a link wider than the whole pane is still split (expected; open it from `Enter` › open link).

## Every emoji in `:` search (D103)

- [ ] In the input, `:cool`: 😎 first, 🆒 among the results; `:coo` also offers the cook 🧑‍🍳, the cookie 🍪 and the Cook Islands flag; `:thumbsup` and `:+1` still give 👍. `:cookie:` (closing colon) turns into 🍪, `:smiling_face_with_sunglasses:` into 😎. In the reaction picker (`+`, then type), the same searches work.
- [ ] Results look right in kitty directly and inside tmux: no boxes or misaligned rows for anything offered (try `:flag`, `:family`, `:keycap`, `:face`).

## Reaction picker and reactions in Message info (D104)

- [ ] Select a message, `+`: the row ends with a muted `/ search`, and the footer lists `/ search`. On a fresh database the row is ❤️ 👍 👎 😂 😮 😢.
- [ ] React with `/` → `fire` → `Enter`, then open the picker on another message: 🔥 is first, followed by the defaults (no duplicates). React with 👍 from the row: now 👍 🔥 …. Quit and restart faro: the row is the same.
- [ ] `+` `/` `face`: 10 rows show, with `1/50` at the right of the prompt; holding `↓` scrolls the list, the `›` row stays visible and the counter follows; `↑` back to the top works. In a short pane (shrink the tmux pane) fewer rows show and nothing overflows. Check in kitty directly and inside tmux (emoji aligned, no stray cells).
- [ ] On a message with reactions from several people (a group in `faro demo`), `i`: a `Reaction:` row per person, e.g. `❤️ Alice`, yours as `You`, the same emoji next to each other.

## Version line (D97)

- [x] After `git pull && cargo build`: `faro --version` prints `faro 0.1.0-dev (<hash> <date>)` matching `git log -1 --format='%h %cd' --date=short`; the logo screen (no chat open) shows `v0.1.0-dev (<hash> <date>)` under the tagline ("unofficial Signal client for the terminal"); About shows the same after `faro`. With an uncommitted edit to a tracked file and a rebuild, the hash gets a `+`.

## Sidebar markers (D96)

- [x] In `faro demo`: groups show `#` before the name (sidebar and `Ctrl+P` › Chats; people have no mark in either). Set a group to mentions only (`@` in the sidebar): an `@` appears at the row's right edge. Mute a chat (`Space` › Mute): `⊘` there instead. With unread messages the count comes first (`3 ⊘`). Markers stay visible on the open chat's row and line up in one column. Unmute / notify all: the marker goes.

## About (D94)

- [x] `Ctrl+P` › Commands › *About faro*: a centred box with the small lighthouse in the theme's colours, the version, https://getfaro.dev and the repository as full, clickable links, the licence, credits, then your config file and data folder with the paths lined up; `Esc` closes it. In a narrow window (about 60 columns) the lighthouse is left out and the text is cut cleanly.

## Web demo (M13 Phase 3, D113–D119)

**Setup:**
1. Build the demo: `crates/faro-web/build.sh`. It needs `cargo install wasm-bindgen-cli --version <the Cargo.lock version> --locked`; the script prints the exact command if it's missing.
2. Serve the folder, from the repo root: `python3 -m http.server -d crates/faro-web/www 8000` (from anywhere else the path is wrong and every request gets a 404).
3. Open `http://localhost:8000/` in each browser. On a remote machine, forward the port with `ssh -L 8000:localhost:8000`.

**Results:** for each row, write ✓, ✗ (add a note below) or – (not applicable) in the Chrome, Firefox and Safari columns.

**2026-10-13, owner, Chrome on macOS:** every row passes except copy: `y` froze the demo until a reload. Cause: the page was served over plain `http://orion.local`, which has no `navigator.clipboard`, and calling it threw. Fixed: copying there shows a notice instead (re-check `y` over http and over https/localhost). The bell is now off in the demo (`demo.toml`), so it no longer flashes constantly. Speed: repaint avg 1.18 ms, frame avg 2.15 ms, p95 2.7 ms. Firefox and Safari not tested yet.

| Check (what to look for) | Chrome | Firefox | Safari |
|---|---|---|---|
| **First frame:** Scranton Branch open (since D123; it used to be the chat list and the animated lighthouse), the same as the poster on getfaro.dev; JetBrains Mono text; sidebar and pane borders straight and joined; footer says `connected · demo` | | | |
| **Glyphs:** open a chat (bubbles are rounded by default here; try every Bubble style in `Ctrl+P` › Settings): corners and edges smooth, no gaps or seams between rows; the logo's beam and stars are dots; `↳ ✎ ❝` look like the rest of the text | | | |
| **Emoji:** flags (🇩🇪🇷🇴 side by side), ZWJ families, skin tones (🫶🏽), ❤️ and ✌️ in the demo chats: each in colour, centred in its cells, nothing overlapping the next character, rows stay aligned | | | |
| **Keys:** `Alt+J/K` switch chats (on macOS Option+J/K too), `Tab` cycles focus and never leaves the canvas, `Ctrl+P` opens the palette, `Esc` closes it, readline keys in the input (`Ctrl+A/E/K/U`, `Alt+B/F`), `Alt+Backspace` deletes a word | | | |
| **Browser chords stay the browser's:** `Ctrl+R`/`Cmd+R` reloads, `Ctrl+W`/`Cmd+W` closes the tab (faro doesn't offer it in hints), `Cmd`/`Ctrl` `+`/`-`/`0` zoom, `F12` opens the developer tools | | | |
| **Paste:** `Ctrl+V`/`Cmd+V` with multi-line text in the clipboard: it lands in the input as one draft with its newlines; nothing is sent | | | |
| **Sending:** type a message, `Enter`: it shows as sent, later read; cast members reply, react and type over time | | | |
| **Mouse:** click a chat, a message, the input; wheel scrolls messages and the list (trackpad scrolling smooth, not too fast); right-click opens faro's menu, not the browser's; while the canvas isn't focused, the wheel scrolls the page instead | | | |
| **Resize and zoom:** resize the window and zoom with `Cmd`/`Ctrl` `+`/`-`: the grid refits the window, text stays sharp, nothing is left over from the old size | | | |
| **Copy and links:** select a message, `y`, paste elsewhere: the text arrives. Open a link (`Enter` › open link): a new tab with the page. On an attachment, *Copy path*: a "Not in the web demo" notice | | | |
| **Images (D135):** in a chat with photos or stickers (Pam's watercolour, Jim's stapler) they show as real pictures, like faro in kitty, filling the box above the `📎` line; scrolled half off the top they're cut, not squashed; with the palette or a popup open they turn into a blank panel and come back when it closes; `Ctrl+P › Settings › Inline images › halfblocks` switches them to half-blocks and `auto` back; `v` opens the viewer; drawing is right after scrolling | | | |
| **Voice notes:** `x` on a voice note plays it with sound, the progress and waveform move, `x` again stops; `t` shows a transcript marked `[demo]` | | | |
| **Not in the browser:** `Ctrl+P` › *Send a file…* and *Save to Downloads* on an attachment show "Not in the web demo: try it in your terminal" and leave nothing open | | | |
| **Bell and title:** with the chat list focused and a background chat getting messages, the panel's border flashes; the tab title stays the page's own ("faro · Signal, in your terminal"), with no unread count | | | |
| **Focus:** click outside the canvas (or add `?unfocused` to the URL): incoming messages stay unread until you click back in | | | |
| **Quit:** `Ctrl+Q`: "faro exited · ↺ start again"; clicking it starts a fresh demo with working keys | | | |
| **Speed:** `?bench` in the URL (or `await bench()` in the console): `frame avg` under 4 ms on a mid-range laptop; flooding (`Alt+J/K` quickly through busy chats) never stutters | | | |

Notes (browser, version, OS, what went wrong):

- [ ] **Starts mostly read (D134):** the demo opens with only Scranton Branch (3) and Jim Halpert (2) showing unread counts, the footer says `5 unread`, and the open branch shows a "new messages" line above its 3 newest messages. Clicking into the demo clears the branch's count; new live messages add counts as they arrive. `faro demo --fresh` in a terminal also starts with at most those two chats unread (on the logo, nothing open; its shorter backlog may not include Jim's chat).

## M8: terminal matrix (D50; run after M7 against the real backend, and once now with the demo)

Columns: **direct** = faro straight in kitty; **tmux** = kitty → tmux (with the README's tmux settings); **SSH** = kitty → ssh → tmux on the other machine; **mosh** = kitty → mosh → tmux. Mark each cell ✓, ✗ (add a note below) or – (not applicable). Also try one other terminal per OS (WezTerm/Ghostty/Alacritty/foot on Linux, iTerm2 and Terminal.app on macOS) for the rows marked †.

| Check (what to look for) | Linux direct | Linux tmux | Linux SSH | Linux mosh | macOS direct | macOS tmux | macOS SSH | macOS mosh |
|---|---|---|---|---|---|---|---|---|
| **Rendering †:** borders straight, no stray characters after scrolling, resizing and flooding (`faro demo --activity 50 --no-faults`) | | | | | | | | |
| **Emoji:** emoji-heavy chats aligned; under mosh compatible emoji (no notice at startup; "mosh detected" appears only when you reattach to a running faro through mosh, and `Ctrl+P` › Settings › Inline images says "mosh"), elsewhere full emoji | | | | | | | | |
| **Colours †:** `:` Colours shows the expected detection (truecolor in kitty and tmux; 256 in Terminal.app / plain SSH without tmux); each theme readable; `system` follows the terminal scheme | | | | | | | | |
| **Mouse:** click a conversation, a message, the input; wheel scrolls messages and the list; right-click menu; `:` Mouse › off lets the terminal select text | | | | | | | | |
| **Clipboard (OSC 52):** select a message, `y`, paste in another app on the machine you sit at | | | | | | | | |
| **Bell:** a message in a background conversation rings (kitty bell / tmux bell flag in the status line) | | | | | | | | |
| **Title:** window or pane title shows `faro (N)`; the old title comes back on quit | | | | | | | | |
| **Focus events:** switch to another window/pane and back: messages arriving meanwhile stay unread and ring; on return they're read. Resizing an unfocused terminal must not mark them read (D125). | | | | | | | | |
| **Bracketed paste:** paste a multi-line text into the input: it arrives as one message draft with its newlines, nothing is sent early | | | | | | | | |
| **Keys:** `Alt+J/K`, `Alt+1..9`, `Shift+Tab`, `Alt+Enter`/`Shift+Enter` new line, `F1`, `Ctrl+P` all reach faro | | | | | | | | |
| **Ctrl+L:** repaints the whole screen; nothing freezes | | | | | | | | |
| **Quit and restore:** `Ctrl+Q` leaves the shell as it was (cursor visible, no mouse escape garbage when clicking afterwards, title restored) | | | | | | | | |

Notes (terminal, versions, what went wrong):

- 2026-10-13, owner: copying a message with `y` over mosh works (pastes on the machine the owner sits at). v0.1.0 installs: Homebrew (`brew install harababurel/tap/faro`) on the Mac mini and `faro-bin` from the AUR on the Arch server both succeeded; `faro` and `faro-git` were each installed at least once while publishing them to the AUR. Not yet tried: the `.deb` and building from source.
- 2026-10-17, owner: the v0.1.1 `.deb` (`faro_amd64.deb` from the latest release) installed on a Debian server with `sudo apt install ./faro_amd64.deb`, and the demo runs. apt's notice that `_apt` couldn't read the file in the home directory is harmless (apt reads it as root instead). Not yet tried: building from source.

- 2026-10-13, owner's sign-off instead of cell-by-cell marks: weeks of daily use on the real account on the Mac mini (kitty direct; SSH and mosh from kitty on macOS and Blink on iPadOS), and `faro demo` on Arch (orion: tmux and no tmux, SSH and mosh, from the same clients). Nothing wrong noticed. Not covered: Linux direct on a desktop, and terminals other than kitty/Blink (the FAQ says "should work" for those).

- 2026-10-10, Terminal.app → SSH (seen while checking clipboard paste): emoji glitches and misalignment in faro. The fish prompt's Nerd Font symbols don't render there either, so the font/terminal setup is the first suspect; look at it properly in the matrix run.

## Website: static page (M13 Phase 1)

The template is `site/template/` (WEBSITE.md §7 Phase 1). Preview the built page with `site/build.sh <empty out dir>` and open its `index.html` (a `file://` URL is enough; the generator fills the placeholders and hashes the assets). Check in Chrome, Firefox and Safari.

- [ ] **Poster (chunk 4a):** the panel shows a real faro frame — the conversation list on the left, `Scranton Branch 📄` open on the right with the fire-drill scene, footer `● connected · demo · … unread`; the dark poster shows in the dark scheme and the light one in the light scheme, and the toggle swaps them with the page; the poster's text is selectable; a screen reader reads exactly one poster (one `<title>`: "faro running in a terminal: …").
- [ ] **OG image (chunk 4b):** `curl -s <page> | grep og:image` names the hashed `og.<hash>.png`; open that URL (or paste the page URL into a social preview debugger, e.g. developers.facebook.com/tools/debug): 1200×630, `faro` in bold + the tagline above the dark frame, no broken-glyph boxes (emoji in the frame are simply absent — `Scranton Branch` has no 📄, sidebar rows lose their flags), text legible at thumbnail size (~600 px wide).
- [ ] **Without JavaScript** (browser setting or devtools): everything is readable; the install section shows its one command block with no tabs; the theme toggle and Copy buttons are gone; the FAQ opens and closes; the poster SVG shows with its text selectable.
- [ ] **Phone layout (~390 px wide):** the poster stays readable (its text not scaled below legibility), the note "faro is a keyboard app. Open this page on a computer…" sits under it, the nav wraps without overlapping, and the install commands scroll sideways inside their blocks instead of stretching the page.
- [ ] **Light/dark:** the page follows the OS scheme; the toggle (sun/moon icon, top right) switches it, the icon flips, and after a reload the chosen theme is applied without a flash of the other theme. The choice survives visiting `/privacy` and `/terms`; nothing is sent to the server.
- [ ] **Copy buttons:** Copy on the hero command and on each install block copies the exact commands (comments included), the button reads "Copied ✓" for two seconds and back to "Copy"; an `Install copied` event with the block&rsquo;s `method` (`brew`, `aur`, `deb`, `pkg`, `cargo`) shows up in the Plausible dashboard. The button never covers command text; long lines scroll.
- [ ] **Analytics opt-out:** "Don't count my visits" in the footer lands on the home page with the parameter stripped from the URL, the footer then says "Analytics off in this browser." and the link reads "Count my visits again"; reloads and further clicks record **no** pageview or events in the dashboard (check after a minute). "Count my visits again" restores counting. The privacy page's wording matches this behaviour.
- [ ] **Keyboard-only:** `Tab` walks skip link → nav → toggle → links → buttons → FAQ → footer; every focused element shows the amber ring; the skip link jumps to the content; FAQ items open with `Enter`; no focus trap anywhere.
- [ ] **Reduced motion** (OS setting): hover/focus colour changes are instant, no transitions; with the setting off, the transitions are short and don't move layout.
- [ ] **One text column (2026-10-13):** on a wide window, the footer's links and text line up with the text sections above (hero, install, FAQ): same left and right edges, centred; only the header and the demo are wider. On Privacy, Terms and the 404 page the text and the footer share that same centred column. On a phone, all of them keep the same side margins.
- [ ] **Text under the demo (2026-10-13):** the key hints, the theme buttons and the "Nothing you type leaves your browser" line use the demo's full width (the theme buttons don't wrap early); once the live demo has loaded, their left edge lines up with the live demo's left edge. In fullscreen they still sit under the demo.
- [ ] **Favicon and tab title (2026-10-13):** the tab shows the small lighthouse on a dark rounded tile, on the home page, Privacy, Terms and a 404, in light and dark browser themes; adding the page to an iPhone/iPad home screen uses the same lighthouse. The tab title stays "faro · Signal, in your terminal" after the live demo starts and while messages arrive (no unread count).

## Website: preload and handover (M13 Phase 4, D124)

**Setup:** build the site with the demo: `site/build.sh <empty out dir>` (it builds the wasm too; it needs the wasm32 target and wasm-bindgen-cli, see `site/deploy/README.md`). Serve it over http — `python3 -m http.server -d <out dir> 8000` — and open `http://localhost:8000/`: `demo.js` fetches `/demo/manifest.json`, so a `file://` URL never gets past the poster. Check in Chrome, Firefox and Safari on a desktop.

- [ ] **Handover:** a moment after the page loads, the poster turns into the live demo without a click, with no visible jump — the first live frame is the poster's picture (same chat, same cells, same colours); the chat is alive (messages arrive, `Ctrl+P` works once you click in).
- [ ] **Progress line:** with DevTools network throttling (Fast 3G / Slow 4G) a line reads `loading faro · X KB / Y KB` over the poster's footer row while the wasm arrives, and the poster stays until the swap; it never shows a blank box.
- [ ] **Scheme follows:** the page's toggle and the OS's light/dark switch flip the demo between `faro-dark` and `faro-light` while its theme is one of those; after picking another theme in `Ctrl+P` › Themes, the toggle and the OS switch leave the demo alone.
- [ ] **Quit and restart:** `Ctrl+Q` in the demo → "faro exited · ↺ start again" over the frame; clicking it frees the old demo and starts a fresh one with working keys.
- [ ] **Hero CTA:** "▶ Try it here, no install" scrolls to the panel and focuses the canvas — typing goes to faro straight away; before the demo is live the same button starts the load.
- [ ] **Save-Data:** with *Save-Data* on (Chrome DevTools › Network › Data Saver, or the equivalent browser setting) there is no preload: the poster stays with a "▶ Start the demo (N MB)" button, and clicking it starts the demo.
- [ ] **Preloading switched off** (the emergency switch, §6.8): on a test server, copy `demo/manifest.no-preload.json` over `demo/manifest.json` and reload → the button instead of a preload, and it starts the demo.
- [ ] **Narrow window** (below ~1000 px wide): the poster stays, no button and no preload — the grid is fixed at 120 columns, so the page gives the poster treatment rather than unreadable text.
- [ ] **Colours (the `light-dark()` fix, D124):** the light scheme draws the cream page with dark text and the dark amber accent, the dark scheme the dark page with light text and the bright amber; the poster, code blocks, borders and the panel all match the scheme (they used to be swapped).

Historical D124 gap: resizing did not refit the canvas. D126 adds font refitting
on the fixed 120×34 grid; include resize/fullscreen in the panel-control checks
below. Very small windows scroll rather than shrinking the font below 13 px.

Notes (browser, version, OS, what went wrong):

## Website: focus and Escape (M13 Phase 4.3a, D125)

Owner deployed `778dcaf` on 2026-10-13; these checks are explicitly deferred,
not marked as passed. Agent work on panel controls can continue independently.

Use the built site over http/localhost as in "Website: preload and handover";
check Chrome, Firefox and Safari. These are browser/input checks, not a claim
that headless Chromium covers every real browser.

- [ ] **Starts unfocused:** autostart does not move page focus. The live panel says "live · click to type" with a neutral border; typing and scrolling still belong to the page.
- [ ] **Enter the demo:** clicking the canvas or the hero CTA gives faro the keys and turns the frame border amber. The hint explains Esc and clicking outside; palette and chat keys work, and the wheel scrolls faro instead of the page.
- [ ] **Escape one step at a time:** open the palette or a message menu, then press Esc: only that overlay closes. Repeat with an autocomplete, reply, edit or staged attachment. Esc then returns to the input and closes the chat, preserving its draft; only the next Esc with nothing left to close releases the canvas and restores the neutral hint/border.
- [ ] **Outside plain text:** while typing a draft, click the page's non-focusable heading or safety text. The panel loses its keys immediately, without closing the chat or losing the draft; keys and wheel belong to the page until you click back in. Right-clicking an unfocused canvas opens the browser's menu, not faro's; middle-click retains the browser's normal behaviour.
- [ ] **Keyboard exit:** Tab can reach the canvas from the page. Inside, Tab cycles faro's panes; after escaping all the way out, Tab continues to the next page control instead of trapping the visitor in the demo. Browser-reserved reload/close/zoom chords stay the browser's.
- [ ] **Away and back:** switch tabs or applications with a chat open. Incoming messages stay unread while away; returning restores faro's focus only if the canvas was still active. Clicking outside before switching away must not return the keys to faro on return.
- [ ] **Resize while unfocused:** click outside and resize or zoom the page. Faro stays unfocused and messages are not silently marked read. D126 refits the font while preserving the 120×34 grid; tiny windows scroll at the 13 px minimum.
- [ ] **Quit/restart:** after exit the hero CTA takes you to the restart button, not the dead canvas. After restarting from the exit overlay, focus hints, outside-click dismissal and the Esc chain still work; no duplicate handlers or freezing.

Notes (browser, version, OS, what went wrong):

## Website: panel controls (M13 Phase 4.3b, D126)

Deferred at the owner's request (2026-10-13). Agent/headless checks do not
replace Chrome, Firefox and Safari checks on a real computer.

- [ ] **Themes:** the theme menu (D140, was chips) lists all themes in three groups and switches the app immediately; picking in faro's palette (`Ctrl+P`) updates the menu, previews included, and Escape there restores it. An explicit choice survives page light/dark changes. No setting survives a page reload.
- [ ] **Restart:** toolbar and exit-overlay restart produce a fresh demo with the same cast/scenes. Drafts/history reset, chosen theme/motion stay for the visit; old audio stops and keys still work after repeated restarts.
- [ ] **Fullscreen:** the entire panel and controls are visible. Enter/exit button and browser Escape work, no clipping at normal laptop sizes, and returning refits the normal panel without stealing focus. Rejected/unsupported fullscreen shows a clear message instead of breaking the demo.
- [ ] **Keyboard Lock:** Chromium may request permission. Declining still permits ordinary fullscreen; Escape always exits. Clicking a control, switching windows/tabs, quitting or restarting releases any lock, and the page never traps browser shortcuts while the canvas is unfocused. Firefox/Safari work without Keyboard Lock.
- [ ] **Motion:** a system reduced-motion preference starts with a still lighthouse (Esc to the empty screen to see it); messages/scenes continue. There is no motion button any more (D140); the palette setting still works.
- [ ] **Fallbacks:** no JavaScript, phone/small-screen poster, slow connection and load failure leave unusable controls hidden. After quit only restart/fullscreen-exit remain usable; a failed restart returns to a retryable poster.

Notes (browser, version, OS, what went wrong):

## Website: demo analytics (M13 Phase 4.4, D127)

Deferred owner checks; local automated checks do not verify the deployed
Plausible dashboard. Use a fresh page load and enable counting only if desired.

- [ ] **Funnel:** successful automatic/manual starts show `Demo started` with `how=auto|button`; click the canvas for `Demo focused`, then send a message for `Demo message sent`. Each appears once per page load; blur/refocus, further messages and restart do not repeat them. Incoming messages and failed sends do not count.
- [ ] **Themes:** committed chip/palette changes show `Theme changed` with only the chosen theme name. Preview/cancel, choosing the current theme, page scheme changes and restored restart choices are silent.
- [ ] **Privacy:** inspect `/api/event` requests: no typed message, draft, recipient or message identifier is sent. Use “Don't count my visits”, reload and interact: no analytics events. Blocking the tracker does not break sending, themes or restart.

Notes (browser, version, OS, what went wrong):

## Website: phone frames (M13 Phase 4.5, D128)

Deferred owner checks after 4.5b integration. Local automated checks do not
replace real-phone and Chrome/Firefox/Safari checks.

- [ ] **Readable frames:** once integrated, the conversation, palette and Themes stills stay legible on a phone without shrinking the whole desktop UI. Dark/light colours, selected theme marker, text alignment and emoji look correct.
- [ ] **Gallery and fallback:** swipe between the three views; the computer-only explanation is visible. Initially small/coarse-pointer devices fetch no manifest/wasm, and the gallery remains useful without JavaScript. Check portrait/landscape and returning to laptop width; at 320 px the gallery pans rather than shrinking text or making the whole page scroll sideways.
- [ ] **Scheme:** OS light/dark and explicit page overrides show matching stills, including explicit dark with a light OS preference. Emoji/complex graphemes remain intact; outlined Latin is aligned and legible.
- [ ] **Resize and fullscreen:** shrinking a running/loading demo leaves no hidden active canvas/audio or stolen keys; growing starts unfocused and restores theme/motion choices without another wasm fetch. Fullscreen keeps the demo, not the gallery, and exit into a narrow window returns to stills.
- [ ] **Network recovery:** a failed manifest request can retry after narrowing/widening; a stalled wasm download returns to Start after about 30 seconds and a later successful attempt starts normally.
- [x] **iPad with keyboard/trackpad:** on an iPad with a Magic Keyboard attached, the live demo loads like on a laptop; detached (touch only), the phone gallery shows. Owner, 2026-10-13: passes on an iPad Pro M4 with the Magic Keyboard attached (live demo) and detached (gallery).

Notes (browser, version, OS, what went wrong):

## Website: browser CI (M13 Phase 4.6, D130)

Local/CI Chromium coverage does not replace the deferred Chrome/Firefox/Safari
and real-device checks above. Check the first actual GitHub site-job result when
available; local green runs do not mean the remote job ran.

- [ ] **Failure diagnostics:** when a browser assertion fails in CI, the uploaded `browser-report` artifact has a readable report and relevant failure screenshots. Optional native fullscreen denial is labelled skipped, not passed.
- [ ] **Real-device matrix:** run the existing focus/panel/gallery checks in real browsers when convenient; retain deferred status for emoji fonts, macOS Option keys, trackpads, high-DPI screens and phone/fullscreen permissions until actually checked.

## Website: 404, robots, sitemap (M13 Phase 5)

The nginx template gained `error_page 404 /404.html` with an `internal`
location — apply the updated config on the server before checking the status
codes (the owner deploys; `site/deploy/README.md`).

Owner, 2026-10-13 (Arch server, `sites.d/getfaro.dev.conf` edited by hand): status 404, the title, the CSP header, robots' sitemap line and 3 sitemap `<loc>`s all correct with `curl`. Not yet looked at in a browser.

- [x] **404 (curl part):** status, title and security headers.
- [ ] **404:** visit `https://getfaro.dev/nope` (and a missing URL at depth, e.g. `/a/b`): the styled page says "Page not found" with the normal header, footer and colours, and a link home that works; `curl -si https://getfaro.dev/nope | head -1` shows `404`. Requesting `/404.html` directly also gives 404 (the location is internal), and the page is not indexed (`robots` meta).
- [x] **robots and sitemap:** `https://getfaro.dev/robots.txt` loads as plain text and names the sitemap; `https://getfaro.dev/sitemap.xml` loads as XML with a filled `<lastmod>` date, and every `<loc>` opens a real page.

## Website: landing page polish (D140)

Check in Chrome, Firefox and Safari on a computer, after the owner deploys.

- [ ] **No jump at the handover:** load the page and watch the panel for the first few seconds. When the live demo takes over (the clock in the messages starts moving, *live · click to type* appears), the frame keeps its size and place, the theme menu row and the hint line appear in space that was already there, and nothing below the panel moves. At most a short fade. Repeat at a few window widths, at browser zoom 90 % and 110 %, and on a Retina screen.
- [ ] **CTA label:** on a computer it reads "▶ Try it here, no install" from the first moment and never changes; on a phone, and with JavaScript off, "▶ See it here, no install".
- [ ] **Hero:** the title is on one line on a laptop and tablet, two balanced lines on a phone; the button and the install box beside it have the same height and line up; the facts line under them is one line on a laptop.
- [ ] **Page theme switch:** three icons (system, light, dark), system selected on a first visit. Light and dark stick across reloads; system follows the OS when you change its appearance, and stores nothing. The demo follows the page in all three. Arrow keys move between the three when one is focused. On a phone the switch sits beside the logo.
- [ ] **Footer:** one row of links (Source, Contact, Privacy, Terms, Don't count my visits) and two short lines; the commit link opens the right tree on GitHub.

Notes (browser, version, OS, what went wrong):

## Website: tour video (D143)

Check after the owner deploys (with the updated nginx config), in Chrome, Firefox and Safari on a computer, and Safari on an iPhone.

- [ ] **Link:** *▶ Watch a 30-second tour* sits under the panel's caption on a computer and under the phone gallery's note on a phone.
- [ ] **Nothing early:** in the browser's network panel, no `.mp4` request until the link is clicked.
- [ ] **Plays:** the click opens a dialog over the page; the video starts at once, muted and looping, with controls; on the iPhone it plays inline (not forced fullscreen) and fullscreen works from its controls.
- [ ] **Closes:** Esc, the Close button and a click outside the video each close it, and the video stops; opening it again resumes without a second download (network panel).
- [ ] **No JavaScript:** with JavaScript off, the link opens the MP4 itself.
- [ ] **Caching:** the MP4's response has `Cache-Control: public, max-age=31536000, immutable`.

Notes (browser, version, OS, what went wrong):

## presage bump (D147)

On the test account (`--data-dir ~/.local/share/faro-test --allowlist ~/.local/share/faro-test/allowlist.toml`), or your own account, with a release build of the bump. Owner, 2026-10-21: all pass on the personal account on the Mac mini (branch `presage-bump`, `95ef28c`).

- [x] faro starts and connects (footer `connected`); the existing history and contacts are still there (no store migration).
- [x] A message from the phone's contact on the allowlist arrives in faro; a reply from faro arrives on the phone.
- [x] A message sent from the phone to an allowed chat shows in faro as ours (sync transcript).
- [x] Reading a chat on the phone clears its unread count in faro (read sync).
- [x] The log has no `dropped a sync message that isn't from this account` line during these checks (our own sync messages still pass).

## Update checks (D148)

With a release build, a scratch `--data-dir` and `--config` (or your own; the check never touches Signal data). `FARO_LOG=debug` shows each check in the log.

- [ ] **Off by default:** with a fresh config, `Ctrl+P › Settings` shows *Updates › Check for updates* off, and the log has no `update check` lines (nothing is sent).
- [ ] **On asks now:** flipping it on shows "Update checks on…", the config file gets `[updates] check = true`, and the log says `update check done` with the latest release within seconds.
- [ ] **Up to date:** on the latest release nothing else changes: no notice, no `↑` in the footer.
- [ ] **Newer release:** with a build whose version is older than the latest release (e.g. set `version = "0.1.0"` in the workspace `Cargo.toml` and build), the footer says "faro x.y.z is available (you have 0.1.0)…" for about 10 s, then `↑ x.y.z` stays after the connection status; the logo screen and About show "faro x.y.z is available".
- [ ] **Once per run:** restarting within 12 hours shows the notice again at launch without a new request (no `update check done` line); leaving faro running doesn't repeat the notice.
- [ ] **Release notes:** `Ctrl+P › Commands › Release notes for faro x.y.z` opens the tag's GitHub page (over SSH: copies the link).
- [ ] **Off hides it:** flipping it off removes the `↑` marker, the logo line and the palette item at once.
- [ ] **Offline:** with the network down, turning it on shows no error; the log has `update check failed` at debug level.
- [ ] **Demo:** in `faro demo` the switch is dimmed with "not in the demo".

Notes (version, OS, what went wrong):

## Contact sync between faro instances (D151)

Two machines linked to the same account, both on a build with the fix. Owner, 2026-10-23: all pass with 0.1.7 on the Mac mini and the Linux home server.

- [x] Start faro on machine A, then on machine B. Neither crashes; B's log has `contacts synced from the phone` twice (the phone's list and A's), and maybe `contact avatar runs past the end of the contact list` for A's.
- [x] Restart A while B runs: same, the other way round.
- [x] Contacts and their names are unchanged on both (A's list never overwrites the phone's with junk).

Notes (version, OS, what went wrong):

## Input box wraps on words (D153)

- [ ] **Words move down whole:** in a chat, type a sentence longer than the input box. A word that doesn't fit moves to the next line whole instead of being cut; the cursor follows it, and the line above keeps its trailing space (no line starts with a space).
- [ ] **Cursor at the edge:** with a word ending exactly at the box's right edge followed by a space, move the cursor onto that space with `←`/`→`: it sits just past the text, inside the box (never on the border), and typing there works.
- [ ] **Long words and links:** paste a URL wider than the box: it is split between characters (nothing hidden); a shorter URL after some words moves to its own line whole. Emoji and CJK text wrap without stray characters, directly and inside tmux.
- [ ] **Resize:** with a long draft, resize the terminal narrower and wider; the draft rewraps on words each time and the cursor stays on the character it was on.

Notes (version, OS, what went wrong):

## Message previews in the list (D154)

- [ ] **Off by default:** after upgrading, the conversation list looks exactly as before (one row per conversation) and `config.toml` is unchanged. In `Ctrl+P` › Settings › Conversations, "Message previews" is off and "Time in the list" and "Typing and drafts" are dimmed with "needs message previews".
- [ ] **Turning them on:** flip "Message previews": each conversation takes two rows, with the newest message under its name after a dim `╰─` branch (names and previews easy to tell apart) and its time on the right (`10:42` today, `Mon` this week, `3 Oct` older). The config file gets `previews = true`. Flipping it off returns to one row.
- [ ] **Not read by being shown:** with previews on and another chat open (or nothing open), have someone message you. The preview updates, the unread count rises, and on their phone the message stays delivered, not read, until you open the chat.
- [ ] **What a preview says:** your own last message starts with `You:`; in a group, other people's start with their name; a photo shows `📎 caption` or `📎 file name`; a voice note `▶ Voice message 0:12`; a message deleted for everyone `Message deleted`; an edit on the phone updates the preview.
- [ ] **Typing and drafts:** someone typing shows `typing…` (in a group, `Name is typing…`) in place of the preview; leave a half-typed message in a chat and switch away: that chat shows `Draft: …`. Turning "Typing and drafts" off always shows the last message (and the ` …` after the name comes back for typing).
- [ ] **Time setting:** turning "Time in the list" off removes the times; with `[messages] timestamps = "relative"` they read `5m`, `3h`, `2d`.
- [ ] **Mouse and scrolling:** clicking either row of a conversation opens it; the wheel scrolls smoothly; moving with `Alt+J/K` (or `↑`/`↓` in the list) keeps both rows of the highlighted conversation in view; the conversation menu (`Space`) opens beside it.
- [ ] **Narrow and emoji:** with long names, emoji in names and previews, and a narrow terminal, nothing overflows the sidebar border and the unread count stays at the edge (directly and inside tmux).

Notes (version, OS, what went wrong):

## Resizing the conversation list (D156)

- [ ] **Unchanged by default:** after upgrading, the list is 30 columns wide as before and `config.toml` has no `sidebar_width` line.
- [x] **Drag:** hover the line between the list and the chat: the list's border lights up. Press and drag right and left: the list follows the mouse smoothly (directly and inside tmux, and over SSH), never narrower than 20 columns or so wide that the chat gets under 40. Release: the footer says "Conversation list: N columns" and `config.toml` gets `sidebar_width = N`. Restart: the width is kept.
- [ ] **A click isn't a resize:** clicking the border without moving changes nothing; clicking inside the list still opens conversations; text selection and scrolling elsewhere work as before.
- [x] **Keys:** `Alt+.` widens and `Alt+,` narrows by 2 columns; at either end the footer says it can't go further; with the list hidden (`Alt+S`) it says so.
- [ ] **Palette:** `Ctrl+P` › Settings › Appearance › Sidebar width: moving through 24/30/40/50 previews each width; Enter keeps it; Custom… takes a typed number (and refuses `12` or text); `Ctrl+R` on the setting goes back to 30.
- [ ] **Small terminal:** with a wide list (50), shrink the terminal: the list gets narrower so the chat keeps its room, and grows back when the terminal does; the setting stays 50.
- [ ] **With previews:** a wider list shows more of each message preview.

Notes (version, OS, what went wrong):

- 2026-12-08, owner, kitty → ssh → tmux (demo): mouse hover/drag resize and `Alt+.` / `Alt+,` keys passed (`Ctrl+F` search, `:fire` emoji popup, and `@dw` mention popup also passed in the same session).

## Initials avatars (D158)

- [ ] **Off by default:** after upgrading, the list looks as before and `config.toml` has no `avatars` line.
- [ ] **Turning them on:** `Ctrl+P` › Settings › Conversations › Avatars: moving to "initials" previews it; Enter keeps it and writes `avatars = "initials"`.
- [ ] **Shapes:** without previews each name has a small pill (`▐AB▌`); with previews a rounded square over both rows. The corners and edges are smooth, with no gaps or stray half-cells, in kitty, inside tmux, and over mosh (and with the `system` theme / 16 colours).
- [ ] **Initials and colours:** two-word names show both initials, one-word names their first two letters, numbers digits; a person's badge has the colour their name has in group chats; a group's colour stays the same across restarts. Readable in dark and light themes.
- [ ] **Unread:** with avatars the dot is gone, but the count at the edge and the bold name still show which chats are unread.
- [ ] **Selection and resizing:** the highlighted row's background runs around the badge cleanly; a wider or narrower list (D156) keeps the badge whole.

Notes (version, OS, what went wrong):

## Sending attachments after the uploadLength fix (D159)

- [x] **Picture:** send a picture (palette › Send a file…, or paste its path) to an allowed chat; it's delivered and shows on the phone.
- [ ] **Other files and voice:** a non-picture file is delivered too; a large one (tens of MB) still uploads.

Notes (version, OS, what went wrong):

- 2026-12-10, owner, iPad Pro Blink Shell → ssh → tmux (personal account): sent a file via `Ctrl+P` › *Send a file…* to Note to self; delivered and shown on phone.

## Profile pictures: spike (D160)

Checked with stand-in pictures (`FARO_SPIKE_AVATARS`, since removed: `faro demo` now draws its own, D161). The items still open can be checked with the demo as described in the next section.

- [x] **kitty inside tmux:** each of the 9 chats shows a round picture in place of its initials square, crisp and not stretched; initials show for a moment at start, then the pictures appear without flicker.
- [ ] **Scrolling:** make the window short enough that the list scrolls; `Alt+J`/`Alt+K` through the list and the mouse wheel: pictures move with their rows, a half-shown entry at the top or bottom shows half its picture, nothing lags or leaves ghosts behind.
- [ ] **Selection:** the highlighted row's background shows around the round picture's corners (not a coloured square).
- [x] **Overlays:** `Ctrl+P` and popups (`Space` on a chat, `@mention` / `:shortcode:` / `/slash` completions): pictures outside the box stay visible, any picture partly overlapped by the box is cleanly clipped at the box border without bleeding on top of the overlay, and full pictures return immediately when it closes.
- [x] **Over SSH (kitty → ssh → tmux):** the same as above; startup is not noticeably slower; scrolling stays smooth.
- [ ] **Reattach:** detach tmux and attach again (same terminal, then another kitty window): pictures come back (or `Ctrl+L` brings them back).
- [x] **Where pictures can't be drawn:** over mosh, in a terminal without graphics (or `[media] inline_images = "halfblocks"`), and with previews off: initials only, as before.
- [x] **Your verdict:** good enough to build the real thing (fetching from Signal)? Anything that looked off (size, round vs square, delay)?

Notes (version, OS, terminal, what went wrong):

- 2026-11-05, owner, kitty → ssh → tmux on smithers (Debian): "they look nice". Over mosh they didn't show until reconnecting with ssh (expected: initials over mosh, D78).
- 2026-12-08, owner, kitty → ssh → tmux (demo): overlay image clipping under `Ctrl+P` and `Space` menus passed.

## Profile pictures from Signal (D161)

Turn them on: `Ctrl+P` › Settings › Conversations › Previews on, Avatars "pictures" (or `[conversations] previews = true`, `avatars = "pictures"`).

- [ ] **Demo:** `faro demo --fresh`: within a few seconds every chat but the number-only one gets a picture (groups show three heads); the number-only chat keeps its initials. Quit and start again (without `--fresh`): the pictures are there at once.
- [ ] **Test account (kitty → ssh → tmux):** chats with people who have a profile picture show it; groups with a picture show theirs; people and groups without one keep initials. Your own Note to self shows your picture.
- [ ] **Only when asked:** with Avatars "off" or "initials", `<data dir>/pictures/` stays empty (nothing is fetched).
- [ ] **Allowlist:** with `--allowlist`, chats off the list get no picture (and the log has no errors beyond "not allowed").
- [x] **Refresh:** change a test contact's (or a group's) picture on the phone; faro keeps the old one. Quit faro, run `faro refresh-pictures` (with the same `--data-dir` if you use one): it says how many it forgot. Start faro: the new picture appears; names may show as numbers for a moment, then come back.
- [ ] **Offline start:** start faro with the network off: initials; when the network comes back, the pictures arrive without a restart.
- [ ] **Files:** `ls -l <data dir>/pictures`: `0600` files in a `0700` folder, `.pic` for pictures and empty `.none` for chats without one.

Notes (version, OS, terminal, what went wrong):

- 2026-12-10, owner, orion: `faro --data-dir /tmp/faro-enc-test refresh-pictures` cleanly cleared 5 saved pictures, 8 profiles, 4 profile pictures, and 1 group picture.

## Previews and pictures by default (D162)

- [x] **Upgrade:** with a config that doesn't set `previews` or `avatars`, the list now has two rows per chat with previews; in kitty (also over ssh, inside tmux) each chat has its picture (initials only for chats without one, and for a moment while they load).
- [ ] **Over mosh / without graphics:** the list has previews but no badges at all: the unread dot as before, no initials. Detach and reattach from kitty over ssh: badges and pictures appear without a restart (pictures not fetched before are fetched then).
- [ ] **Previews off:** with `previews = false`, no badges in `auto` (one-row entries look as before 0.1.10).
- [ ] **Palette:** `Ctrl+P` › Settings › Conversations › Avatars lists auto, off, initials, pictures; auto is marked current on a fresh config.
- [ ] **Website demo:** previews and round pictures in the list (the number-only chat has none), pictures kept while scrolling, and pictures outside `Ctrl+P` / popups stay visible and cleanly clipped at the overlay border.

Notes (version, OS, terminal, what went wrong):

- 2026-12-08, owner, kitty → ssh → tmux (demo, fresh config): two-row previews and round profile pictures enabled by default passed.

## Safety numbers and key changes (D163)

- [x] **Info sidebar (`Alt+I`):** open a direct chat and press `Alt+I`: a `Safety number` section shows `Not verified` (or `✓ Verified`) above 3 rows of 4 five-digit groups (60 digits total). In `faro` on a linked account, compare the 60 digits with Signal on your phone (Chat settings › View safety number): they match.
- [x] **Popup (`Popup::SafetyNumber`):** in a direct chat, open `Space` (conversation menu) or `Ctrl+P` › *Verify safety number…*: a centred box shows the contact's name, verification status, the 3×4 five-digit groups, and key hints (`v` verify, `u` mark unverified, `y` copy, `Esc` close).
- [x] **Verify / unverify & sync:** press `v` in the safety-number popup: status changes to `✓ Marked as verified` (and `✓ Verified` in `Alt+I`), and Signal on your phone shows the contact as verified. Press `v` again (or `u`): status updates and syncs back. Press `y`: the 12 five-digit blocks are copied to the clipboard.
- [x] **Key change & send guard:** when a contact's identity key changes, faro shows a warning banner above the input (`⚠ Safety number with <Name> changed — verify before sending`) and refuses to send (`Enter`) until you open *Verify safety number…* and press `v` (verify) or `a` (approve new key).

Notes (version, OS, terminal, what went wrong):

- 2026-11-06, owner: all 4 checks passed on personal account (60-digit safety number matched Signal on phone, two-way verification sync worked, and simulated key change showed warning banner, blocked sending, and cleared on approval/verification).

## History transfer on link (M11, D164)

With a fresh scratch `--data-dir` (and `--allowlist` if using the test account):

- [x] **Transfer prompt on phone:** run `faro link --data-dir <scratch>` and scan the QR code on your phone: Signal on your phone asks whether to transfer message history (*Transfer message history* / *Don't transfer*).
- [x] **Transfer & import:** choose *Transfer message history* on your phone: `faro link` prints `Waiting for your phone to upload message history (press Ctrl+C to skip)…`, then `Downloading and decrypting message history…`, `Importing transferred history…`, and `Imported N messages, M contacts and K groups.` Start `faro --data-dir <scratch>`: your past conversations, messages, edits, reactions, quotes, mentions, read states, and pin/mute/archive states are already there, and `faro ids --data-dir <scratch>` lists all groups without needing a new message in each group first.
- [ ] **Don't transfer / Ctrl+C skip:** if you choose *Don't transfer* on your phone (or press `Ctrl+C` while waiting), `faro link` finishes cleanly and the device remains linked without history.

Notes (version, OS, terminal, what went wrong):

- 2026-11-06, owner: linked `faro-transfer-test` on personal account; phone prompted to transfer message history, and `faro link` downloaded, decrypted, and imported 64,624 messages, 68 contacts, and 4 groups (45 days of history) in ~35 s.

## Disappearing messages (D165)

- [x] **Header & Info sidebar (`Alt+I`):** in a chat with disappearing messages enabled on Signal (or after setting a timer in `faro`), the conversation header shows `· ◷ <timer>` after the title and `Alt+I` Info shows a `Disappearing messages` section (`◷ <timer>`).
- [x] **Set timer from `faro`:** in a direct chat, open `Space` (conversation menu) or `Ctrl+P` › *Disappearing messages…*: choose an interval (e.g. *5 minutes* or *1 hour*) or *Off*. The header updates immediately and the peer's Signal app reflects the new disappearing-message timer.
- [x] **Outgoing inheritance:** send a message from `faro` in a chat with an active disappearing timer: the message shows `◷` (and `◷ <remaining>` when selected), `i` (*Message info*) shows `Disappears: in <remaining> (<timestamp>)`, and on the recipient's phone the message also has the disappearing-message timer.
- [ ] **Countdown starts on read & full sweep:** receive a disappearing message (e.g. a 30-second or 5-minute timer set from the phone) while another chat is open or the terminal is unfocused: its countdown does not start until you view the message (or read it on your phone). Once the timer runs out, the message disappears automatically from the screen, from `faro.db`, from `<data dir>/attachments/` (if it had a downloaded attachment), and does not reappear after restarting `faro`.

Notes (version, OS, terminal, what went wrong):

- 2026-12-10, owner, iPad Pro Blink Shell → ssh → tmux (personal account): set 5-minute timer from `faro` in a 1:1 chat, synced to phone (`"You set disappearing message time to 5 minutes."`), `Alt+I` Info and `i` Message info countdown (`Disappears: in 3m (2026-12-10 10:35:07)`) passed, and the message automatically disappeared on both `faro` and phone at expiry; disabled timer cleanly afterwards. Incoming-unread-hold sweep still unchecked.

## Quote thread lens (D166)

- [x] **Open via `t` / `T` / menu:** in a chat with a reply chain (e.g. `faro demo` › *Scranton Branch* or *Climbing*, or a real group chat), select any message in a quote chain and press `t` (on a non-voice-note message), `T` (works on voice notes too), or `Enter` › *View quote thread*: `Popup::Thread` opens showing the root message and all direct and transitive replies in chronological order, with the message you invoked it on pre-selected (`▌` accent bar).
- [x] **Standalone message:** press `t` or `T` on a message that neither quotes another message nor has any replies: the footer shows `No quote thread for this message` instead of opening an empty popup.
- [x] **Navigation & actions (`↑↓`/`j k`, `Enter`, `r`, `y`, `Esc`):** step through the thread with `j`/`k` (or `↑`/`↓` / mouse wheel); press `y` to copy a message's body; press `r` to close the lens and start a reply to that message in the input box; or press `Enter` to close the lens and jump the main chat selection directly to that message.
- [x] **Live updates & branching:** when multiple messages in the thread reply to the root (or an earlier message rather than the immediately preceding one), a dim `↳ Author: preview` indicator shows which message they branched from; if a new reply arrives in the chain while `Popup::Thread` is open, it appends to the bottom live.

Notes (version, OS, terminal, what went wrong):

- 2026-12-08, owner, kitty → ssh → tmux (demo): all 4 checks passed.

## System lines for groups, timers and calls (D167)

- [x] **Disappearing timer changes:** in a direct chat (or from your phone), change the disappearing-message timer (e.g. `Space` › *Disappearing messages…* › *1 hour*, then *Off*): a muted system line (`◷ You set disappearing messages to 1h` / `◷ <Name> turned off disappearing messages`) appears in the timeline (centered with `· HH:MM` in Bubbles layout, `* ◷ …` in IRC layout) and in the sidebar preview (`╰─ ◷ …` without a redundant `You:` prefix).
- [ ] **Group renames & member joins/leaves:** in a test group, rename the group or add/remove a member from your phone while `faro` is running: `faro` appends a muted system line (`<Name> named the group "<Title>"`, `<Name> added <Member>`, `<Member> left the group`).
- [ ] **Voice, video & group calls:** place a voice or video call to or from the test account and let it ring then hang up (or answer it on the phone): `faro` shows a transient footer notice while ringing (`☎ Incoming voice call from <Name>`) and a timeline entry (`☎ Incoming voice call from <Name>`), which updates in place to `☎ Missed voice call` / `☎ Answered voice call` / `☎ Outgoing voice call` when the call ends, without incrementing the conversation's unread count or ringing the message bell.
- [ ] **Selection & actions (`y`, `i`):** select a system line in the message pane and press `Enter`: the menu offers only *Copy text* (`y`) and *Message info* (`i`, showing `Event:`); pressing `r`, `+`, `e`, `D`, or `f` does nothing.

Notes (version, OS, terminal, what went wrong):

- 2026-12-10, owner, iPad Pro Blink Shell → ssh → tmux (personal account): disappearing timer system lines (5m and Off) passed.

## Encryption at rest and auto-lock (D168)

- [x] **Encrypt & unlock (`faro encrypt`):** quit `faro` and run `faro encrypt` (with `--data-dir <dir>` if testing on a scratch copy): it prompts twice for a passphrase, encrypts `faro.db`, `presage.db`, `attachments/`, and `pictures/`, and writes `<data dir>/vault.json`. Verify `head -c 8 <data dir>/attachments/*` shows `FAROENC1` and `sqlite3 <data dir>/faro.db "SELECT count(*) FROM messages;"` fails with `file is not a database`. Start `faro`: a centered passphrase card prompts for your passphrase; a wrong passphrase shows `Wrong passphrase`, and the right one opens your conversations, inline images, avatars, and voice notes normally.
- [ ] **Passphrase command (`[security] passphrase_command`):** set `passphrase_command = "printf '…'"` (or `secret-tool` / `security` / `pass`) under `[security]` in `config.toml`: `faro` unlocks automatically at startup without prompting.
- [x] **Rotate & decrypt (`faro passwd`, `faro decrypt`):** quit `faro` and run `faro passwd`: changing the passphrase finishes immediately without re-encrypting the databases or media files. Run `faro decrypt`: `faro.db`, `presage.db`, and all media files return to plaintext and `vault.json` is removed.
- [ ] **Lock screen & auto-lock (`Alt+L`, `auto_lock_mins`):** press `Alt+L` (or `Ctrl+P` › *Lock screen*): the screen masks all conversations and messages behind the `faro locked` card (or prompts to set a session passphrase first if the directory is unencrypted), the window title reads `faro (locked)`, incoming messages are not marked read while locked, and entering the passphrase restores the exact view. Set `Ctrl+P` › Settings › Security › *Auto-lock after inactivity* to `1 min`: leaving `faro` idle for a minute locks the screen automatically.

Notes (version, OS, terminal, what went wrong):

- 2026-12-08, owner, kitty → ssh → tmux (demo): `Alt+L` lock screen, session passphrase setup, `faro demo (locked)` window title, wrong-passphrase rejection, and unlock passed.
- 2026-12-10, owner, orion (scratch copy `/tmp/faro-enc-test`): `faro encrypt` (faro.db + presage.db + 455 media files), wrong-passphrase rejection, right-passphrase unlock, `faro passwd` instant rotation, and `faro decrypt` (456 media files back to plaintext) all passed. `passphrase_command` and `auto_lock_mins` idle trigger still unchecked.

## Message requests and blocking (D176)

- [ ] **Quarantine & privacy guards:** receive a message from an unknown Signal account (not in contacts, no prior outgoing messages): it does not ring the bell or desktop notification, does not appear in `Chats`, and the bottom switch row in the sidebar shows `› Requests (1)` (or `› Requests & archive (N)`). Press `A` to open the archive view: the conversation is listed under `─ Message requests` with `?` at the right edge. Open it and type in the input box without pressing `Enter`: the input banner shows `? Message request  y accept · D delete · b block · ! spam`, `Alt+I` Info shows `Notifications: Silenced (request)`, and the sender's phone receives neither read receipts nor typing indicators nor automatic attachment downloads.
- [ ] **Accept (`y` or reply):** press `y` in the sidebar (or choose *Accept request* in `Space` / `Ctrl+P`, or send a reply): the conversation moves to `Chats`, held read receipts are sent to the peer, and Signal on your phone marks the request accepted.
- [ ] **Block / Unblock (`b`) & send guard:** press `b` on a conversation (or choose *Block* in `Space` / `Ctrl+P`): it moves to `─ Blocked` in the archive view with `⊘` at the right edge, and Signal on your phone shows the conversation as blocked. Open the blocked conversation and press `Enter` on text in the input box: `faro` refuses to send with a warning (`Conversation is blocked — unblock before sending`) and shows `⊘ Conversation is blocked — unblock to send` above the input. Press `b` again (or unblock on your phone): the conversation is unblocked and returns to `Chats`.
- [ ] **Delete (`D`) & Block and report spam (`!`):** on a message request, press `D` (*Delete conversation*) or `!` (*Block & report spam*): the conversation's messages and downloaded attachments are deleted locally, the action syncs to your phone, and restarting `faro` does not resurrect the deleted messages.

Notes (version, OS, terminal, what went wrong):

## Text styles and spoilers (D177)

- [x] **Demo styled messages & spoilers:** run `faro demo` and open *Scranton Branch* or *Jim Halpert*: Dwight's fire-drill announcement renders `ATTENTION.` in bold and `1500 hours` in secondary-coloured monospace; Jim's message renders its spoiler span masked as `░░░░░░░░░░░░░` in muted text, and the sidebar preview also masks the spoiler as `░` without leaking it.
- [x] **Reveal & hide spoilers (`S` / `v` / menu):** select a message containing a spoiler (`↑` or click) and press `S` (or `v`, or `Enter` › *Reveal spoilers*): the `░` mask is replaced by the underlined spoiler text; press `S` again (or *Hide spoilers*) to re-mask it.
- [x] **Compose & send text styles (`Alt+Shift+B`, `Alt+Shift+I`, `Alt+Shift+X`, `Alt+Shift+M`, `Alt+Shift+S`):** in the input box, press `Alt+Shift+B` (bold), `Alt+Shift+I` (italic), `Alt+Shift+X` (strikethrough), `Alt+Shift+M` (monospace), or `Alt+Shift+S` (spoiler) either before typing (an active badge `bold · mono …` appears on the bottom-right of the input border) or while the cursor touches a word: the word renders with that style live in the input box. Send the message (`Enter`): the styles render in the timeline, survive a restart (`faro.db`), preserve across message edits (`e`), and arrive on linked Signal devices as native Signal `BodyRange` formatting.

Notes (version, OS, terminal, what went wrong):

- 2026-12-08, owner, kitty → ssh → tmux (demo): sending a spoiler, revealing/re-masking with `S`, and monospace coloring passed. Found keybinding conflicts in `tmux` (`Ctrl+I` arrived as `Tab`/`FocusNext`, `Ctrl+B` caught by `tmux` prefix) — moved formatting bindings to `Alt+Shift+B/I/X/M/S` and restored readline `Ctrl+E`/`Ctrl+U` (`89fa7f7`).
- 2026-12-10, owner, iPad Pro Blink Shell → ssh → tmux (`demo --fresh` + real Signal Note to self): Jim's seeded spoiler, `Alt+Shift+B/I/X/M/S` compose/send/render, restored `Ctrl+E`/`Ctrl+U`, lowercase `Alt+i`/`Alt+s`, and native Signal `BodyRange` delivery to Signal on phone all passed (after setting Blink Option › Left as modifier = Esc). Also observed Blink (`hterm`) shifting Devanagari rows left by the number of `Mc` vowel signs (`ा`, `ि`, `ी`, `ो`) even though `tmux capture-pane` is aligned; documented in `docs/TERMINALS.md`.

## Standalone bubble height & overlay image clipping

- [x] **Standalone vs clustered 1-line bubble height:** in Rounded and Mixed bubble styles, a standalone 1-line message has the exact same 1.5-cell visual bubble height (octant top/bottom caps) as a 1-line row inside a multi-message cluster.
- [ ] **Overlay image clipping (TUI & web demo):** with profile pictures and inline images visible (kitty direct, kitty → ssh → tmux, halfblock fallback, and the web demo), open `Ctrl+P`, `Space` menus, and `@`/`:`/`/` composer popups: uncovered avatars and inline images stay visible instead of reverting to placeholder blocks, partially covered images clip cleanly at the overlay border without bleeding over the box, and closing or resizing restores the full images without artifacts.

Notes (version, OS, terminal, what went wrong):

- 2026-12-08, owner, kitty → ssh → tmux (demo): standalone vs clustered 1-line rounded bubble height and inline photo clipping under `Ctrl+P` passed; also verified the Devanagari/Indic `GB9c` conjunct alignment fix (`80662a2`). Web demo & halfblock fallback still unchecked.

## Clipboard image paste responsiveness, progress, cancel & typing (`Ctrl+V`)

- [x] **Optimistic bar & live transfer progress:** press `Ctrl+V` with an image on the clipboard: `📎 Reading clipboard…  esc cancel` appears immediately above the input, updates to `📎 Waiting for kitty/Ghostty — allow clipboard prompt  esc cancel` while waiting on the permission prompt, counts live bytes (`📎 Pasting image · X.Y MB  esc cancel`) on large pastes over SSH, shows `📎 Processing image…  esc cancel` while converting/saving (noticeable on large macOS TIFF screenshots), and settles into the staged attachment bar in the same 1-row slot without jumping the timeline.
- [x] **Instant `Esc` / `Ctrl+C` cancel:** press `Ctrl+V` and hit `Esc` (or `Ctrl+C`) while the terminal permission prompt is open, or mid-transfer while a large image is streaming over SSH: the paste bar disappears immediately without freezing the UI or dumping base64 text into the input box; if you later click *Allow* on a leftover terminal prompt, the late reply is swallowed silently and `<data dir>/attachments/clipboard-*` has no orphaned file.
- [ ] **Type ahead while pasting & premature `Enter` guard:** press `Ctrl+V` on a multi-MB image over SSH and immediately type a caption (including multi-byte UTF-8 / emoji, `Backspace`, and arrow keys): characters appear live in the input box while the image transfers; pressing `Enter` before staging finishes keeps the text and warns (`Wait for the image to finish pasting (or Esc to cancel)`) instead of sending the text without the image.
- [ ] **Local OS clipboard responsiveness:** run `faro` locally (outside OSC 5522 or in local tmux without `allow-passthrough`) and press `Ctrl+V` on a screenshot: fallback to the OS clipboard happens without a 3-second stall, and typing stays responsive while `wl-paste`/`xclip`/`osascript` reads and converts the image.

Notes (version, OS, terminal, what went wrong):

- 2026-12-08, owner, kitty → ssh → tmux (demo): optimistic bar, live status transitions, and instant `Esc` cancel with zero base64 leak all passed. Typing while `Pasting image` was actively streaming arrived in one intact batch once the transfer finished — this is expected transport-level queuing in kitty/SSH (kitty writes the multi-MB OSC 5522 reply and subsequent keystrokes into one FIFO stream to SSH; `faro` already forwards non-packet bytes immediately as they arrive). Local OS clipboard fallback unchecked.


## Names instead of hex IDs

- [ ] **A known name stays:** with a group whose members aren't in your phone's contacts, let one of them send a message after faro starts: their profile name stays (it used to turn into 8 hex characters until the next start).
- [ ] **Someone joins a group while faro runs:** add a person to a group from the phone: within a few seconds their messages, mentions and the member list show their profile name, without a restart.
- [x] **People outside the address book (D179):** people you chat with who aren't in the phone's contacts show their Signal profile name a few seconds after faro connects (first run after the update; later starts have them at once), not 8 hex characters. The log has `read contacts from Signal's storage`.
- [x] **Quiet groups (D179):** a group nobody has written in since `faro link` appears in the list a few seconds after faro connects, with its name and members. The log has `groups from Signal's storage are up to date added=N`.
- [ ] **Nicknames from Signal (D179):** give someone a nickname in the Signal app on the phone, restart faro: the nickname shows in the list, in groups and in mentions. A nickname set in faro still wins.

Notes (version, OS, terminal, what went wrong):

- 2026-12-10, owner, iPad Pro Blink Shell → ssh → tmux (personal account): no 8-character hex IDs shown; `faro.log` confirmed `read contacts from Signal's storage contacts=23 groups=1` and `groups from Signal's storage are up to date added=0`. Also fixed missing `Note to self` seeding (`df44e9d`).

## Visual skins (`[ui] skin`)

- [ ] **Live preview & persistence (`Ctrl+P` › Settings › Skin):** with no chat open (so the lighthouse is visible), open `Ctrl+P` › *Settings › Skin* and arrow through `auto`, `default`, `festive`, `spooky`, `storm`, and `sakura`: each skin switches the colour palette, full-pane ambient sky, lighthouse animation, wordmark gradient, and pane/palette borders live (`festive` midnight blue + snowfall & fairy lights, `spooky` midnight violet + moon/bats/wisps & double borders, `storm` slate navy + rain/lightning & thick borders, `sakura` twilight rose + drifting petals). Pressing `Esc` reverts; pressing `Enter` saves `[ui] skin` to `config.toml`.
- [ ] **Chat palettes, dividers, light themes & `reduce_motion`:** open a chat under each skin (`festive`, `spooky`, `storm`, `sakura`) on both a dark (`faro-dark`) and light (`faro-light`) theme, and toggle *Reduce motion*: bubbles, date/unread dividers, sidebar section headers, and input borders match the skin with zero alignment shifts (including in Blink/tmux/mosh), and `reduce_motion` freezes the full-pane sky and lighthouse cleanly.

Notes (version, OS, terminal, what went wrong):

## Turning off read receipts (D180)

- [ ] **In-app toggle & persistence (`Ctrl+P` › Settings › Messages › Read receipts):** toggle *Read receipts* off in `Ctrl+P` › Settings › Messages: `config.toml` records `read_receipts = false`, the row shows `* off`, `Ctrl+P` › *Doctor* counts it as modified, and `Ctrl+R` resets it to `on`.
- [ ] **Real Signal account (`read_receipts = false`):** with `read_receipts = false`, receive a message from another account and open the conversation in faro: the unread badge clears in faro and on your phone (read sync), while the sender sees delivered-only (no read receipt).

Notes (version, OS, terminal, what went wrong):

## Binary ACI fields on Signal iOS 8.41+ (D181)

- [ ] **Read sync clears unread on iOS 8.41+:** chat with a contact in faro (receiving and reading incoming messages while the chat is open), then check Signal on iPhone (iOS 8.41+): all read incoming messages are marked read with no leftover unread badge.
- [ ] **Replies, reactions and `@mentions` on iOS 8.41+:** from faro, send a quoted reply, a reaction (and reaction removal), and a group `@mention`: all three appear properly on Signal iOS 8.41+.

Notes (version, OS, terminal, what went wrong):

## Recording voice notes (D184)

- [ ] **Capture with a real microphone:** with `ffmpeg` installed, press `Ctrl+R` in a chat (also `Ctrl+P` › *Record a voice note*). On Linux with PipeWire/PulseAudio (or plain ALSA) the bar shows `● 0:01 …  enter stop · esc discard` with a meter that follows your voice within a fraction of a second. Without `ffmpeg` the notice says to install it.
- [ ] **macOS:** the first recording makes macOS ask for microphone access for the terminal; after allowing it, the meter moves. (The avfoundation inputs are untested.)
- [ ] **Stop and discard:** `Enter` or `Ctrl+R` stops and shows `🎤 voice note 0:0x ▁▃… · NN KB  esc remove` above the input; `Esc` while recording discards without anything staged; typing letters (and `Space`) while recording does nothing; `Ctrl+P` still opens the palette.
- [ ] **Send and interop:** press `Enter` on the staged voice note: it appears as `▶ 0:0x ▂▄▆… · NN KB`, `x` plays it back (use your own ears), and in **Signal on the phone** (Android and iOS) it shows as a voice message with a waveform and plays. The file is small (about 4 KB per second).
- [ ] **Limits and refusals:** over SSH or mosh `Ctrl+R` says the microphone would be the remote machine's and suggests *Send a file…*; with a file already staged, while editing a message and with no chat open it refuses with a notice. Switching to another chat, `Alt+L` and `Ctrl+Q` during a recording throw it away (no file is left in `<data dir>/attachments/`). A recording stops by itself after 15 minutes (optional, slow).
- [ ] **Web demo:** on getfaro.dev `Ctrl+R` still reloads the page (the demo's config unbinds it); *Record a voice note* in the palette answers that the demo has no microphone to use, and nothing is recorded.

Notes (version, OS, terminal, what went wrong):
