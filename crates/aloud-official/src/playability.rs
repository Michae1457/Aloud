//! Official catalog **list signals** from ncm-cli search / playlist / detail JSON.
//!
//! Fields such as `visible`, `playFlag`, and `plLevel` are personalized list hints.
//! They may be shown in the UI, but they are **not** the logged-in user's final
//! play entitlement. Final playability is the result of official `ncm-cli play`
//! (see official player play / queue paths). Do not use this evaluator to hard-gate
//! `POST /v1/official-player/play` or queue add/replace.
//!
//! Signals marked here (for display / advisory `OfficialTrack.playable`):
//! - `visible == true`
//! - `plLevel != "none"` when the field is present
//! - `freeTrailFlag == false` when the field is present (not trail-only)
//! - `playFlag` truthy when the field is present
//!
//! Do not invent unofficial checks beyond what the official CLI/docs expose.

use serde_json::Value;

/// Derive advisory list playability from an official CLI song object.
///
/// A `false` result means list fields look unfavorable — not that official play
/// must be refused before `ncm-cli play` is attempted.
pub fn evaluate_playability(item: &Value) -> (bool, Option<String>) {
    let visible = boolish(item, &["visible", "Visible"]);
    let play_flag = boolish(item, &["playFlag", "play_flag", "PlayFlag"]);
    let free_trail = boolish(item, &["freeTrailFlag", "freeTrialFlag", "free_trail_flag"]);
    let pl_level = stringish(item, &["plLevel", "pl_level", "PlLevel"]);

    if visible == Some(false) {
        return (
            false,
            Some("Track is not visible/playable on the official catalog".into()),
        );
    }

    if play_flag == Some(false) {
        return (
            false,
            Some("Official playFlag is false for this track".into()),
        );
    }

    if let Some(level) = pl_level.as_deref() {
        if level.eq_ignore_ascii_case("none") {
            return (
                false,
                Some("Official plLevel is none (no playable source)".into()),
            );
        }
    }

    if free_trail == Some(true) {
        return (
            false,
            Some("Track is free-trail only (freeTrailFlag=true), not full official play".into()),
        );
    }

    // If none of the negative signals fired: require visible==true when present,
    // otherwise accept when playFlag is true or fields are absent after login search.
    if visible == Some(true) {
        return (true, None);
    }
    if play_flag == Some(true) {
        return (true, None);
    }
    if visible.is_none() && play_flag.is_none() && pl_level.is_none() && free_trail.is_none() {
        // Sparse object — treat as unknown/unplayable rather than pretend.
        return (
            false,
            Some("Playability fields missing from official catalog item".into()),
        );
    }

    // visible missing but no negative flags (e.g. only plLevel=standard)
    if visible.is_none() && free_trail != Some(true) && play_flag != Some(false) {
        if pl_level
            .as_deref()
            .is_some_and(|l| !l.eq_ignore_ascii_case("none"))
        {
            return (true, None);
        }
    }

    (
        false,
        Some("Track does not meet official playability baseline".into()),
    )
}

fn boolish(v: &Value, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(b) = v.get(*key).and_then(|x| x.as_bool()) {
            return Some(b);
        }
        if let Some(n) = v.get(*key).and_then(|x| x.as_i64()) {
            return Some(n != 0);
        }
        if let Some(s) = v.get(*key).and_then(|x| x.as_str()) {
            let lower = s.to_lowercase();
            if matches!(lower.as_str(), "true" | "1" | "yes") {
                return Some(true);
            }
            if matches!(lower.as_str(), "false" | "0" | "no") {
                return Some(false);
            }
        }
    }
    None
}

fn stringish(v: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = v.get(*key).and_then(|x| x.as_str()) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn visible_false_is_advisory_list_signal() {
        // List signal only — callers must not 403 play/queue on this alone.
        let (ok, reason) = evaluate_playability(&json!({"visible": false, "playFlag": true}));
        assert!(!ok);
        assert!(reason.is_some());
    }

    #[test]
    fn baseline_playable() {
        let (ok, _) = evaluate_playability(&json!({
            "visible": true,
            "playFlag": true,
            "plLevel": "standard",
            "freeTrailFlag": false
        }));
        assert!(ok);
    }

    #[test]
    fn pl_level_none_unplayable() {
        let (ok, _) = evaluate_playability(&json!({
            "visible": true,
            "plLevel": "none"
        }));
        assert!(!ok);
    }

    #[test]
    fn free_trail_unplayable() {
        let (ok, _) = evaluate_playability(&json!({
            "visible": true,
            "freeTrailFlag": true
        }));
        assert!(!ok);
    }
}
