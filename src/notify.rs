//! Desktop notifications, so hotkey presses give visible feedback.

use std::process::{Command, Stdio};

/// How long a notification stays up, in milliseconds.
const TIMEOUT_MS: &str = "3000";

pub fn info(title: &str, body: &str) {
    send("normal", title, body);
}

pub fn error(title: &str, body: &str) {
    send("critical", title, body);
}

fn send(urgency: &str, title: &str, body: &str) {
    let ok = Command::new("notify-send")
        .args(["-a", "savemanager", "-u", urgency, "-t", TIMEOUT_MS])
        // Replace the previous savemanager notification instead of stacking.
        .args(["-h", "string:x-canonical-private-synchronous:savemanager"])
        .args([title, body])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("(could not show a notification; is notify-send installed?)");
    }
}
