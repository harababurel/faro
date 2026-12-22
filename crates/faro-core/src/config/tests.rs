use super::*;

/// The template with every `# key = value` line uncommented (explanations stay comments).
fn uncommented(template: &str) -> String {
    template
        .lines()
        .map(|line| match line.strip_prefix("# ") {
            Some(rest) if rest.contains(" = ") && !rest.ends_with('.') => rest.to_owned(),
            Some(_) | None => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_fresh(text: &str) -> Parsed {
    parse(text, &Config::default())
}

#[test]
fn the_template_parses_to_the_defaults() {
    let parsed = parse_fresh(&template(""));
    assert_eq!(parsed.problems, vec![]);
    assert_eq!(parsed.config, Config::default());
}

#[test]
fn every_setting_is_in_the_template_with_its_default() {
    let template = template("");
    let defaults = Config::default();
    for setting in SETTINGS {
        let (_, key) = setting.split();
        let line = format!("# {key} = {}\n", setting.get(&defaults));
        assert!(template.contains(&line), "{} missing: {line}", setting.path);
        assert!(!setting.help.is_empty() && !setting.help.contains('\n'));
    }
}

#[test]
fn uncommenting_every_default_changes_nothing() {
    let text = uncommented(&template(""));
    assert!(text.contains("\nlayout = \"bubbles\""), "{text}");
    let parsed = parse_fresh(&text);
    assert_eq!(parsed.problems, vec![]);
    assert_eq!(parsed.config, Config::default());
}

#[test]
fn key_constants_name_settings() {
    for path in [
        key::THEME,
        key::REDUCE_MOTION,
        key::EMOJI,
        key::COLORS,
        key::SKIN,
        key::SIDEBAR_WIDTH,
        key::ALLOWLIST,
        key::RESTORE_SESSION,
        key::PREVIEWS,
        key::PREVIEW_TIME,
        key::PREVIEW_ACTIVITY,
        key::AVATARS,
        key::LAYOUT,
        key::BUBBLE_STYLE,
        key::DENSITY,
        key::TIMESTAMPS,
        key::READ_RECEIPTS,
        key::AUTO_DOWNLOAD,
        key::INLINE_IMAGES,
        key::VOICE_PLAYER,
        key::VOICE_TRANSCRIBE,
        key::VOICE_TRANSCRIBE_COMMAND,
        key::VOICE_TRANSCRIBE_MODEL,
        key::VOICE_TRANSCRIBE_URL,
        key::VOICE_TRANSCRIBE_LANGUAGE,
        key::VOICE_TRANSCRIBE_MAX_SECS,
        key::MOUSE,
    ] {
        assert!(setting(path).is_some(), "{path}");
    }
}

#[test]
fn image_protocol_choices_parse_and_write_back() {
    for mode in InlineImages::ALL {
        let parsed = parse_fresh(&format!("[media]\ninline_images = \"{}\"\n", mode.name()));
        assert_eq!(parsed.problems, vec![]);
        assert_eq!(parsed.config.media.inline_images, *mode);
        let edit = parsed.config.edit(key::INLINE_IMAGES).unwrap();
        let written = super::edit::set("# keep this comment\n", edit.path, &edit.value).unwrap();
        assert!(written.contains("# keep this comment"));
        assert_eq!(parse_fresh(&written).config.media.inline_images, *mode);
    }
}

#[test]
fn skin_choices_parse_write_back_and_resolve_dates() {
    for skin in Skin::ALL {
        let parsed = parse_fresh(&format!("[ui]\nskin = \"{}\"\n", skin.name()));
        assert_eq!(parsed.problems, vec![]);
        assert_eq!(parsed.config.ui.skin, *skin);
        let edit = parsed.config.edit(key::SKIN).unwrap();
        let written = super::edit::set("", edit.path, &edit.value).unwrap();
        assert_eq!(parse_fresh(&written).config.ui.skin, *skin);
    }
    assert_eq!(Config::default().ui.skin, Skin::Auto);
    assert_eq!(Skin::Auto.resolve_month_day(4, 1), ActiveSkin::Sakura);
    assert_eq!(Skin::Auto.resolve_month_day(4, 20), ActiveSkin::Sakura);
    assert_eq!(Skin::Auto.resolve_month_day(4, 21), ActiveSkin::Default);
    assert_eq!(Skin::Auto.resolve_month_day(10, 7), ActiveSkin::Default);
    assert_eq!(Skin::Auto.resolve_month_day(10, 20), ActiveSkin::Spooky);
    assert_eq!(Skin::Auto.resolve_month_day(11, 1), ActiveSkin::Spooky);
    assert_eq!(Skin::Auto.resolve_month_day(11, 2), ActiveSkin::Default);
    assert_eq!(Skin::Auto.resolve_month_day(12, 9), ActiveSkin::Default);
    assert_eq!(Skin::Auto.resolve_month_day(12, 10), ActiveSkin::Festive);
    assert_eq!(Skin::Auto.resolve_month_day(12, 25), ActiveSkin::Festive);
    assert_eq!(Skin::Auto.resolve_month_day(1, 5), ActiveSkin::Festive);
    assert_eq!(Skin::Auto.resolve_month_day(1, 6), ActiveSkin::Default);
    assert_eq!(Skin::Storm.resolve_month_day(12, 25), ActiveSkin::Storm);
    assert_eq!(Skin::Default.resolve_month_day(12, 25), ActiveSkin::Default);
}

#[test]
fn settings_are_read() {
    let parsed = parse_fresh(
        "theme = \"other\"\n\
         [ui]\nemoji = \"compatible\"\n\
         [conversations]\nallowlist = true\n\
         [messages]\nlayout = \"irc\"\ndensity = \"compact\"\ntimestamps = \"relative\"\n\
         read_receipts = false\n\
         [media]\nauto_download = \"all\"\ninline_images = \"halfblocks\"\n\
         [voice]\nplayer = \"mpv\"\ntranscribe = \"local\"\ntranscribe_command = \"whisper-cli\"\n\
         transcribe_model = \"medium\"\ntranscribe_language = \"en\"\ntranscribe_max_secs = 180\n\
         auto_transcribe = true\ntranscribe_remote_model = \"whisper-1\"\n\
         [notifications]\nbell = false\ndesktop = \"osc\"\nprivacy = \"preview\"\n\
         [mouse]\nenabled = false\n",
    );
    assert_eq!(parsed.problems, vec![]);
    let c = parsed.config;
    assert_eq!(c.theme, "other");
    assert_eq!(c.ui.emoji, EmojiChoice::Compatible);
    assert!(c.conversations.allowlist);
    assert_eq!(c.messages.layout, MessageLayout::Irc);
    assert_eq!(c.messages.density, MessageDensity::Compact);
    assert_eq!(c.messages.timestamps, TimestampFormat::Relative);
    assert!(!c.messages.read_receipts);
    assert_eq!(c.media.auto_download, AutoDownload::All);
    assert_eq!(c.media.inline_images, InlineImages::Halfblocks);
    assert_eq!(c.voice.player, "mpv");
    assert_eq!(c.voice.transcribe, TranscribeMode::Local);
    assert_eq!(c.voice.transcribe_command, "whisper-cli");
    assert_eq!(c.voice.transcribe_model, "medium");
    assert_eq!(c.voice.transcribe_language, "en");
    assert_eq!(c.voice.transcribe_max_secs, 180);
    assert!(c.voice.auto_transcribe);
    assert_eq!(c.voice.transcribe_remote_model, "whisper-1");
    assert!(!c.notifications.bell);
    assert_eq!(c.notifications.desktop, DesktopNotifications::Osc);
    assert_eq!(c.notifications.privacy, NotificationPrivacy::Preview);
    assert!(!c.mouse.enabled);
}

/// D145: transcription is asked for (`t`) unless switched to automatic,
/// and the local model is multilingual `small`.
#[test]
fn transcription_defaults() {
    let voice = Config::default().voice;
    assert!(!voice.auto_transcribe);
    assert_eq!(voice.transcribe_model, "small");
    assert_eq!(voice.transcribe_remote_model, "gpt-4o-mini-transcribe");
}

/// Before D145 one `transcribe_model` served both modes: in remote mode it
/// meant the endpoint's model, so it moves there (with a warning), and the
/// local model is the default again.
#[test]
fn a_remote_transcribe_model_moves_to_transcribe_remote_model() {
    let parsed =
        parse_fresh("[voice]\ntranscribe = \"remote\"\ntranscribe_model = \"whisper-1\"\n");
    assert_eq!(parsed.config.voice.transcribe_remote_model, "whisper-1");
    assert_eq!(parsed.config.voice.transcribe_model, "small");
    assert_eq!(parsed.problems.len(), 1, "{:?}", parsed.problems);
    assert!(
        parsed.problems[0]
            .text
            .contains("transcribe_remote_model = \"whisper-1\"")
    );

    // Local mode, or both models written: nothing moves.
    let local = parse_fresh("[voice]\ntranscribe = \"local\"\ntranscribe_model = \"turbo\"\n");
    assert_eq!(local.config.voice.transcribe_model, "turbo");
    assert_eq!(local.problems, vec![]);
    let both = parse_fresh(
        "[voice]\ntranscribe = \"remote\"\ntranscribe_model = \"turbo\"\n\
         transcribe_remote_model = \"whisper-1\"\n",
    );
    assert_eq!(both.config.voice.transcribe_model, "turbo");
    assert_eq!(both.config.voice.transcribe_remote_model, "whisper-1");
    assert_eq!(both.problems, vec![]);
}

#[test]
fn inline_and_dotted_tables_work_too() {
    let parsed = parse_fresh("messages = { layout = \"irc\" }\nmouse.enabled = false\n");
    assert_eq!(parsed.problems, vec![]);
    assert_eq!(parsed.config.messages.layout, MessageLayout::Irc);
    assert!(!parsed.config.mouse.enabled);
}

#[test]
fn the_sidebar_width_is_read_within_its_range() {
    let parsed = parse_fresh("[ui]\nsidebar_width = 42\n");
    assert_eq!(parsed.problems, vec![]);
    assert_eq!(parsed.config.ui.sidebar_width, 42);
    let parsed = parse_fresh("[ui]\nsidebar_width = 12\n");
    assert_eq!(parsed.config.ui.sidebar_width, SIDEBAR_WIDTH);
    assert_eq!(
        parsed.problems,
        vec![Problem::error(
            "ui.sidebar_width: expected a number from 20 to 100, not 12; keeping 30"
        )]
    );
}

#[test]
fn a_bad_value_keeps_the_previous_one_and_names_the_key() {
    let mut previous = Config::default();
    previous.messages.layout = MessageLayout::Irc;
    let parsed = parse(
        "[messages]\nlayout = \"bubble\"\n[mouse]\nenabled = \"no\"\n",
        &previous,
    );
    assert_eq!(parsed.config.messages.layout, MessageLayout::Irc);
    assert!(parsed.config.mouse.enabled);
    assert_eq!(
        parsed.problems,
        vec![
            Problem::error(
                "messages.layout: expected \"bubbles\" or \"irc\", not \"bubble\"; keeping \"irc\""
            ),
            Problem::error("mouse.enabled: expected true or false, not \"no\"; keeping true"),
        ]
    );
}

#[test]
fn a_missing_setting_goes_back_to_its_default() {
    let mut previous = Config::default();
    previous.messages.layout = MessageLayout::Irc;
    let parsed = parse("", &previous);
    assert_eq!(parsed.config, Config::default());
}

#[test]
fn the_old_bubble_corners_setting_is_still_read_with_a_warning() {
    let parsed = parse_fresh("[messages]\nbubble_corners = \"square\"\n");
    assert_eq!(parsed.config.messages.bubble_style, BubbleStyle::Bar);
    assert_eq!(
        parsed.problems,
        vec![Problem::warning(
            "messages.bubble_corners is now messages.bubble_style: write bubble_style = \"bar\""
        )]
    );
    let parsed = parse_fresh("[messages]\nbubble_corners = \"rounded\"\n");
    assert_eq!(parsed.config.messages.bubble_style, BubbleStyle::Rounded);
    // The new name wins.
    let parsed =
        parse_fresh("[messages]\nbubble_corners = \"square\"\nbubble_style = \"rounded\"\n");
    assert_eq!(parsed.config.messages.bubble_style, BubbleStyle::Rounded);
    assert_eq!(
        parsed.problems,
        vec![Problem::warning(
            "messages.bubble_corners is replaced by messages.bubble_style; ignored (remove it)"
        )]
    );
    let parsed = parse_fresh("[messages]\nbubble_corners = \"oval\"\n");
    assert_eq!(parsed.config.messages.bubble_style, BubbleStyle::Auto);
    assert_eq!(parsed.problems.len(), 1);
    assert_eq!(parsed.problems[0].severity, Severity::Error);
}

#[test]
fn a_broken_file_keeps_the_whole_previous_config() {
    let mut previous = Config::default();
    previous.mouse.enabled = false;
    let parsed = parse("[messages]\nlayout = \"irc\"\nmouse = \n", &previous);
    assert_eq!(parsed.config, previous);
    assert_eq!(parsed.problems.len(), 1);
    let problem = &parsed.problems[0];
    assert_eq!(problem.severity, Severity::Error);
    assert!(problem.text.starts_with("line 3: "), "{}", problem.text);
}

#[test]
fn unknown_and_planned_keys_are_warnings() {
    let parsed = parse_fresh(
        "colour = 1\n[messages]\nlayout = \"irc\"\ndensity = \"compact\"\n\
         [voice]\ntranscribe_api_key = \"sk-secret\"\n[nope]\nx = 1\n",
    );
    assert_eq!(parsed.config.messages.layout, MessageLayout::Irc);
    assert_eq!(parsed.config.messages.density, MessageDensity::Compact);
    assert_eq!(
        parsed.problems,
        vec![
            Problem::warning("unknown setting colour; ignored"),
            Problem::warning(
                "voice.transcribe_api_key is ignored: API keys are never read from config.toml; \
                 set $FARO_TRANSCRIBE_API_KEY or $OPENAI_API_KEY"
            ),
            Problem::warning("unknown setting nope; ignored"),
        ]
    );
}

#[test]
fn keybindings_are_collected_in_order() {
    let parsed = parse_fresh(
        "[keybindings.global]\n\"ctrl+k\" = \"palette.open\"\n\"alt+j\" = \"none\"\n\
         [keybindings.messages]\nx = 3\n",
    );
    assert_eq!(
        parsed.config.keybindings,
        vec![
            Keybinding {
                context: "global".into(),
                key: "ctrl+k".into(),
                action: "palette.open".into(),
            },
            Keybinding {
                context: "global".into(),
                key: "alt+j".into(),
                action: "none".into(),
            },
        ]
    );
    assert_eq!(
        parsed.problems,
        vec![Problem::error(
            "keybindings.messages: \"x\" should name an action in quotes"
        )]
    );
}

fn layout(name: &str) -> ConfigValue {
    ConfigValue::Text(name.into())
}

#[test]
fn setting_a_commented_default_uncomments_its_line() {
    let original = template("[keybindings.global]\n# \"ctrl+p\" = \"palette.open\"\n");
    let edited = set(&original, key::LAYOUT, &layout("irc")).unwrap();
    let changed: Vec<(&str, &str)> = original
        .lines()
        .zip(edited.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(
        changed,
        vec![("# layout = \"bubbles\"", "layout = \"irc\"")]
    );
    assert_eq!(original.lines().count(), edited.lines().count());
    assert_eq!(
        parse_fresh(&edited).config.messages.layout,
        MessageLayout::Irc
    );

    // Again: now the key is set, so only its value changes.
    let back = set(&edited, key::LAYOUT, &layout("bubbles")).unwrap();
    assert_eq!(back, original.replace("# layout = ", "layout = "));
}

#[test]
fn setting_keeps_comments_next_to_the_value() {
    let text = "# top\n[messages]\n  layout   = \"irc\"   # mine\n# end\n";
    let edited = set(text, key::LAYOUT, &layout("bubbles")).unwrap();
    assert_eq!(
        edited,
        "# top\n[messages]\n  layout   = \"bubbles\"   # mine\n# end\n"
    );
    assert_eq!(
        set(&edited, key::LAYOUT, &layout("bubbles")).unwrap(),
        edited
    );
}

#[test]
fn a_commented_line_in_another_table_is_left_alone() {
    let text = "[mouse]\n# layout = \"bubbles\"\n[messages]\n# other comment\n";
    let edited = set(text, key::LAYOUT, &layout("irc")).unwrap();
    assert!(edited.starts_with("[mouse]\n# layout = \"bubbles\"\n[messages]\n"));
    assert_eq!(
        parse_fresh(&edited).config.messages.layout,
        MessageLayout::Irc
    );
}

#[test]
fn setting_adds_missing_keys_and_tables() {
    let edited = set("# my config\n", key::LAYOUT, &layout("irc")).unwrap();
    assert_eq!(edited, "# my config\n\n[messages]\nlayout = \"irc\"\n");
    let edited = set(&edited, key::MOUSE, &ConfigValue::Bool(false)).unwrap();
    let edited = set(&edited, key::THEME, &layout("faro-dark")).unwrap();
    let parsed = parse_fresh(&edited);
    assert_eq!(parsed.problems, vec![]);
    assert_eq!(parsed.config.messages.layout, MessageLayout::Irc);
    assert!(!parsed.config.mouse.enabled);
    assert_eq!(
        edited,
        "# my config\n\ntheme = \"faro-dark\"\n\n[messages]\nlayout = \"irc\"\n\n\
         [mouse]\nenabled = false\n"
    );
}

#[test]
fn a_broken_file_is_not_edited() {
    assert!(matches!(
        set("[messages\n", key::LAYOUT, &layout("irc")),
        Err(EditError::Syntax(_))
    ));
    assert!(matches!(
        set("messages = 3\n", key::LAYOUT, &layout("irc")),
        Err(EditError::NotATable(_))
    ));
}

#[test]
fn crlf_files_keep_their_line_endings() {
    let text = "[messages]\r\n# layout = \"bubbles\"\r\n";
    let edited = set(text, key::LAYOUT, &layout("irc")).unwrap();
    assert_eq!(edited, "[messages]\r\nlayout = \"irc\"\r\n");
}

#[test]
fn quoting() {
    assert_eq!(quoted("ctrl+p"), "\"ctrl+p\"");
    assert_eq!(
        parse_fresh(&format!("[keybindings.global]\n{} = \"x\"\n", quoted("\"")))
            .config
            .keybindings[0]
            .key,
        "\""
    );
}

#[test]
fn mentions_finds_set_keys_only() {
    let text = "theme = \"x\"\n[messages]\n# layout = \"irc\"\n[mouse]\nenabled = 3\n";
    assert!(mentions(text, key::THEME));
    assert!(!mentions(text, key::LAYOUT));
    assert!(mentions(text, key::MOUSE));
    assert!(!mentions("[broken", key::MOUSE));
}
