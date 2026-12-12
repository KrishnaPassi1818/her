use aanya_platform::linux::hyprland::{
    build_wtype_args_for_chord, parse_hyprctl_activewindow, parse_hyprctl_clients,
};
use aanya_platform::linux::redact_cmdline;
use aanya_platform::linux::x11::parse_wmctrl_windows;
use aanya_platform::{fuzzy_match_apps, AppEntry, AppId, AppSource};

#[test]
fn parses_recorded_hyprctl_clients_and_activewindow_fixtures() {
    let clients_json = include_str!("fixtures/hyprctl_clients.json");
    let windows = parse_hyprctl_clients(clients_json).expect("valid hyprctl clients fixture");
    assert!(!windows.is_empty(), "expected at least one recorded window");
    for w in &windows {
        assert!(!w.id.0.is_empty());
        assert!(!w.class.is_empty());
    }

    let active_json = include_str!("fixtures/hyprctl_activewindow.json");
    let active = parse_hyprctl_activewindow(active_json)
        .expect("valid hyprctl activewindow fixture")
        .expect("active window present");
    assert!(active.focused);
    assert!(active.pid.is_some());
}

#[test]
fn parses_wmctrl_x11_window_list_fixture() {
    let sample = "0x01e00003  0 12345  10   20  800  600 xterm.XTerm host-box xterm\n\
                  0x02000001  0 12400 100  100  400  300 xmessage.Xmessage host-box Hello World\n";
    let wins = parse_wmctrl_windows(sample);
    assert_eq!(wins.len(), 2);
    assert_eq!(wins[0].id.0, "0x01e00003");
    assert_eq!(wins[0].pid, Some(12345));
    assert_eq!(wins[0].width, 800);
    assert_eq!(wins[1].title, "Hello World");
}

#[test]
fn builds_wtype_chords_and_redacts_cmdline_secrets() {
    assert_eq!(
        build_wtype_args_for_chord("ctrl+s"),
        vec!["-M", "ctrl", "-k", "s", "-m", "ctrl"]
    );
    assert_eq!(
        build_wtype_args_for_chord("ctrl+shift+Return"),
        vec!["-M", "ctrl", "-M", "shift", "-k", "Return", "-m", "shift", "-m", "ctrl"]
    );

    let redacted =
        redact_cmdline("mycli --api-key=secret123 AIzaSyFakeToken123456789012345678901 --ok");
    assert!(!redacted.contains("secret123"));
    assert!(!redacted.contains("AIzaSy"));
    assert!(redacted.contains("--ok"));
}

#[test]
fn fuzzy_match_apps_ranks_exact_and_keyword_matches() {
    let apps = vec![
        AppEntry {
            id: AppId("org.gnome.Calculator".into()),
            name: "Calculator".into(),
            exec: "gnome-calculator".into(),
            categories: vec!["Utility".into()],
            source: AppSource::System,
            generic_name: Some("Calculator".into()),
            keywords: vec!["math".into(), "calc".into()],
            terminal: false,
        },
        AppEntry {
            id: AppId("xterm".into()),
            name: "XTerm".into(),
            exec: "xterm".into(),
            categories: vec!["System".into(), "TerminalEmulator".into()],
            source: AppSource::System,
            generic_name: Some("Terminal".into()),
            keywords: vec!["shell".into()],
            terminal: false,
        },
    ];
    let matches = fuzzy_match_apps(&apps, "calculator", 5);
    assert_eq!(
        matches.first().map(|m| m.1.name.as_str()),
        Some("Calculator")
    );
    let term_matches = fuzzy_match_apps(&apps, "terminal", 5);
    assert_eq!(
        term_matches.first().map(|m| m.1.id.0.as_str()),
        Some("xterm")
    );
}
