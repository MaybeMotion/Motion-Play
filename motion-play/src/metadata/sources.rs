//! The places details and artwork come from.
//!
//! * **Steam store** (no key): `store.steampowered.com/api/appdetails?appids=<id>`
//!   gives description, developers, publishers, release date and genres;
//!   `api/storesearch/?term=<name>` finds a Steam id for games from elsewhere
//!   (only an exact name match is accepted).
//! * **Steam's image server** (no key): `cdn.cloudflare.steamstatic.com/steam/apps/<id>/`
//!   `library_600x900_2x.jpg`, `library_hero.jpg`, `logo.png` (most games; some
//!   recent ones only have newer, unguessable addresses).
//! * **SteamGridDB** (your key, `Authorization: Bearer <key>`):
//!   `www.steamgriddb.com/api/v2/` `games/steam/<id>`, `search/autocomplete/<name>`,
//!   then `grids|heroes|logos|icons/game/<id>`.
//! * **IGDB** (your Twitch app): a client-credentials token from
//!   `id.twitch.tv/oauth2/token`, then `POST api.igdb.com/v4/games` with a query.

use crate::db::Fetched;
use crate::game::{iso_date, normalise_date, ArtKind, Details};
use crate::net::{self, NetError};

/// Lower-case letters and digits only, so "DOOM™" matches "Doom".
pub fn squash(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Turns the few HTML entities Steam uses into text.
fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&amp;", "&").replace("&#39;", "'").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").trim().to_string()
}

// ------------------------------------------------------------ Steam store

/// The Steam id of a game by its name (exact matches only), if it's on Steam.
pub fn steam_search(name: &str) -> Result<Option<u32>, NetError> {
    let url = format!("https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US", net::encode(name));
    let json = net::get_json(&url)?;
    let want = squash(name);
    Ok(json
        .get("items")
        .and_then(|i| i.as_array())
        .and_then(|items| {
            items
                .iter()
                .find(|i| i.get("name").and_then(|n| n.as_str()).is_some_and(|n| squash(n) == want))
                .and_then(|i| i.get("id")?.as_u64())
        })
        .map(|id| id as u32))
}

/// Details from the Steam store.
pub fn steam_details(app_id: u32) -> Result<Option<Fetched>, NetError> {
    let json = net::get_json(&format!("https://store.steampowered.com/api/appdetails?appids={app_id}&l=english"))?;
    let Some(entry) = json.get(app_id.to_string()) else { return Ok(None) };
    if entry.get("success").and_then(|s| s.as_bool()) != Some(true) {
        return Ok(None);
    }
    let Some(d) = entry.get("data") else { return Ok(None) };
    let list = |key: &str| -> Vec<String> {
        d.get(key)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default()
    };
    let genres = d
        .get("genres")
        .and_then(|g| g.as_array())
        .map(|a| a.iter().filter_map(|g| g.get("description")?.as_str()).map(str::to_string).collect())
        .unwrap_or_default();
    Ok(Some(Fetched {
        details: Details {
            description: unescape(d.get("short_description").and_then(|s| s.as_str()).unwrap_or_default()),
            developer: list("developers").join(", "),
            publisher: list("publishers").join(", "),
            release_date: normalise_date(d.pointer("/release_date/date").and_then(|s| s.as_str()).unwrap_or_default()),
            genres,
        },
        source: "steam".into(),
        source_id: app_id.to_string(),
    }))
}

/// Steam's image server address for a kind of artwork (no icons there).
pub fn steam_cdn(app_id: u32, kind: ArtKind) -> Option<String> {
    let file = match kind {
        ArtKind::Cover => "library_600x900_2x.jpg",
        ArtKind::Hero => "library_hero.jpg",
        ArtKind::Logo => "logo.png",
        ArtKind::Icon => return None,
    };
    Some(format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/{file}"))
}

// ------------------------------------------------------------ SteamGridDB

const SGDB: &str = "https://www.steamgriddb.com/api/v2";

/// One picture SteamGridDB offers.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtOption {
    pub url: String,
    pub thumb: String,
    pub width: u32,
    pub height: u32,
}

fn sgdb_get(key: &str, path: &str) -> Result<serde_json::Value, NetError> {
    let auth = format!("Bearer {key}");
    net::get_json_with(&format!("{SGDB}{path}"), &[("Authorization", auth.as_str())])
}

/// SteamGridDB's id for a game: by Steam id when known, else by name.
pub fn sgdb_game(key: &str, steam_id: Option<u32>, name: &str) -> Result<Option<u64>, NetError> {
    if let Some(id) = steam_id {
        match sgdb_get(key, &format!("/games/steam/{id}")) {
            Ok(j) => {
                if let Some(gid) = j.pointer("/data/id").and_then(|v| v.as_u64()) {
                    return Ok(Some(gid));
                }
            }
            Err(NetError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    let j = match sgdb_get(key, &format!("/search/autocomplete/{}", net::encode(name))) {
        Ok(j) => j,
        Err(NetError::NotFound) => return Ok(None),
        Err(e) => return Err(e),
    };
    let want = squash(name);
    let results = j.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
    // An exact name first; otherwise trust the top result only if it's close.
    let pick = results
        .iter()
        .find(|r| r.get("name").and_then(|n| n.as_str()).is_some_and(|n| squash(n) == want))
        .or_else(|| results.first().filter(|r| r.get("name").and_then(|n| n.as_str()).is_some_and(|n| squash(n).starts_with(&want))));
    Ok(pick.and_then(|r| r.get("id")?.as_u64()))
}

/// What SteamGridDB has of one kind for a game, best-rated first.
pub fn sgdb_options(key: &str, game: u64, kind: ArtKind) -> Result<Vec<ArtOption>, NetError> {
    let path = match kind {
        ArtKind::Cover => format!("/grids/game/{game}?dimensions=600x900,342x482,660x930&types=static&nsfw=false"),
        ArtKind::Hero => format!("/heroes/game/{game}?types=static&nsfw=false"),
        ArtKind::Logo => format!("/logos/game/{game}?types=static&nsfw=false"),
        ArtKind::Icon => format!("/icons/game/{game}?types=static&nsfw=false"),
    };
    let j = match sgdb_get(key, &path) {
        Ok(j) => j,
        Err(NetError::NotFound) => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(j.get("data")
        .and_then(|d| d.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    let url = o.get("url")?.as_str()?.to_string();
                    Some(ArtOption {
                        thumb: o.get("thumb").and_then(|t| t.as_str()).unwrap_or(&url).to_string(),
                        url,
                        width: o.get("width").and_then(|w| w.as_u64()).unwrap_or(0) as u32,
                        height: o.get("height").and_then(|h| h.as_u64()).unwrap_or(0) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

// ------------------------------------------------------------ IGDB

/// An IGDB access token, kept until it expires.
#[derive(Default)]
pub struct IgdbToken {
    token: String,
    expires: i64,
}

impl IgdbToken {
    fn get(&mut self, id: &str, secret: &str) -> Result<String, NetError> {
        let now = crate::paths::now_secs();
        if !self.token.is_empty() && now < self.expires - 300 {
            return Ok(self.token.clone());
        }
        let url = format!(
            "https://id.twitch.tv/oauth2/token?client_id={}&client_secret={}&grant_type=client_credentials",
            net::encode(id),
            net::encode(secret)
        );
        let j = net::post_json(&url, &[], "")?;
        let token = j.get("access_token").and_then(|t| t.as_str()).ok_or_else(|| NetError::Refused("IGDB refused the app details".into()))?;
        self.token = token.to_string();
        self.expires = now + j.get("expires_in").and_then(|e| e.as_i64()).unwrap_or(3600);
        Ok(self.token.clone())
    }
}

/// Details from IGDB, by name.
pub fn igdb_details(token: &mut IgdbToken, id: &str, secret: &str, name: &str) -> Result<Option<Fetched>, NetError> {
    let bearer = format!("Bearer {}", token.get(id, secret)?);
    let query = format!(
        "search \"{}\"; fields name,summary,first_release_date,genres.name,involved_companies.company.name,involved_companies.developer,involved_companies.publisher; limit 10;",
        name.replace('"', "")
    );
    let j = net::post_json("https://api.igdb.com/v4/games", &[("Client-ID", id), ("Authorization", bearer.as_str())], &query)?;
    let results = j.as_array().cloned().unwrap_or_default();
    let want = squash(name);
    let Some(g) = results.iter().find(|g| g.get("name").and_then(|n| n.as_str()).is_some_and(|n| squash(n) == want)) else {
        return Ok(None);
    };
    let companies = |role: &str| -> String {
        g.get("involved_companies")
            .and_then(|c| c.as_array())
            .map(|a| {
                a.iter()
                    .filter(|c| c.get(role).and_then(|b| b.as_bool()) == Some(true))
                    .filter_map(|c| c.pointer("/company/name")?.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    Ok(Some(Fetched {
        details: Details {
            description: g.get("summary").and_then(|s| s.as_str()).unwrap_or_default().trim().to_string(),
            developer: companies("developer"),
            publisher: companies("publisher"),
            release_date: g.get("first_release_date").and_then(|d| d.as_i64()).map(iso_date).unwrap_or_default(),
            genres: g
                .get("genres")
                .and_then(|a| a.as_array())
                .map(|a| a.iter().filter_map(|x| x.get("name")?.as_str()).map(str::to_string).collect())
                .unwrap_or_default(),
        },
        source: "igdb".into(),
        source_id: g.get("id").and_then(|i| i.as_u64()).map(|i| i.to_string()).unwrap_or_default(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_matching() {
        assert_eq!(squash("DOOM™ Eternal"), "doometernal");
        assert_eq!(squash("Risk of Rain 2"), squash("risk-of-rain 2"));
        assert_eq!(unescape("&quot;Hi&quot; &amp; bye"), "\"Hi\" & bye");
        assert!(steam_cdn(632360, ArtKind::Cover).unwrap().ends_with("/632360/library_600x900_2x.jpg"));
        assert_eq!(steam_cdn(1, ArtKind::Icon), None);
    }
}
