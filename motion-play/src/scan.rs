//! Library scans: every store provider looks for games on a background
//! thread (reading files, maybe calling the Steam Web API), and the results
//! come back over a channel to be merged into the library. The window keeps
//! drawing smoothly the whole time.

use std::sync::mpsc::{channel, Receiver};

use eframe::egui;

use crate::providers::{self, Availability, DetectedGame, ScanCtx};

/// What one provider found.
pub struct ProviderScan {
    pub provider: &'static str,
    pub name: &'static str,
    pub availability: Availability,
    /// Installed games merged with owned ones, or why the scan failed.
    pub games: Result<Vec<DetectedGame>, String>,
    /// The owned list was fetched (so games missing from it really are gone).
    pub owned_known: bool,
    /// Why the owned list couldn't be fetched (the installed games still count).
    pub owned_problem: Option<String>,
}

/// Scans every store except "manual" (those are only ever added by you).
pub fn spawn(ctx: &egui::Context, scan: ScanCtx) -> Receiver<Vec<ProviderScan>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let results = providers::all()
            .into_iter()
            .filter(|p| p.id() != providers::manual::ID)
            .map(|p| {
                let availability = p.availability();
                let installed = p.scan_installed(&scan);
                let owned = if availability == Availability::Ready { p.list_owned(&scan) } else { Ok(None) };
                let (owned_list, owned_problem) = match owned {
                    Ok(list) => (list, None),
                    Err(e) => (None, Some(e)),
                };
                let owned_known = owned_list.is_some();
                ProviderScan {
                    provider: p.id(),
                    name: p.display_name(),
                    availability,
                    games: installed.map(|i| merge(i, owned_list.unwrap_or_default())),
                    owned_known,
                    owned_problem,
                }
            })
            .collect();
        let _ = tx.send(results);
        ctx.request_repaint();
    });
    rx
}

/// Installed games first; owned games add the ones not installed, and fill
/// in what the installed scan didn't know (play time, last played, cover).
pub fn merge(mut installed: Vec<DetectedGame>, owned: Vec<DetectedGame>) -> Vec<DetectedGame> {
    for o in owned {
        match installed.iter_mut().find(|g| g.provider_game_id == o.provider_game_id) {
            Some(g) => {
                g.playtime_mins = g.playtime_mins.or(o.playtime_mins);
                g.last_played = g.last_played.max(o.last_played);
                g.cover = g.cover.take().or(o.cover);
            }
            None => installed.push(DetectedGame { installed: false, ..o }),
        }
    }
    installed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_owned_into_installed() {
        let g = |id: &str, installed: bool, played: Option<i64>, mins: Option<i64>| DetectedGame {
            provider_game_id: id.into(),
            installed,
            last_played: played,
            playtime_mins: mins,
            ..Default::default()
        };
        let merged = merge(vec![g("1", true, Some(10), None)], vec![g("1", false, Some(20), Some(90)), g("2", true, None, Some(5))]);
        assert_eq!(merged.len(), 2);
        assert!(merged[0].installed);
        assert_eq!(merged[0].last_played, Some(20));
        assert_eq!(merged[0].playtime_mins, Some(90));
        assert!(!merged[1].installed, "owned-only games are never 'installed'");
    }
}
