mod common;

use common::{app, App};
use murmur_core::catalog::CatalogRelease;
use serde_json::{json, Value};

fn day(a: &App, ago: i64) -> String {
    a.db.conn()
        .query_row("SELECT date('now', ?1)", [format!("-{ago} days")], |r| {
            r.get(0)
        })
        .unwrap()
}

fn album(id: &str, title: &str, date: Option<&str>, year: u16) -> CatalogRelease {
    CatalogRelease {
        site: "youtube".into(),
        id: id.into(),
        title: title.into(),
        kind: "album".into(),
        date: date.map(str::to_string),
        year: Some(year),
        ..Default::default()
    }
}

fn titles(v: &Value) -> Vec<&str> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn lists_recent_releases_by_artists_in_the_library() {
    let a = app();
    a.track("Song", "Alpha", None);
    let recent = day(&a, 3);
    let older = day(&a, 40);
    let long_ago = day(&a, 400);
    let year: u16 = day(&a, 0)[..4].parse().unwrap();
    let upload = CatalogRelease {
        site: "soundcloud".into(),
        url: Some("https://soundcloud.com/x/same-day".into()),
        title: "A song off it".into(),
        kind: "track".into(),
        date: Some(recent.clone()),
        ..Default::default()
    };
    *a.sites.releases.lock().unwrap() = vec![
        ("Alpha".into(), album("r1", "Older", Some(&older), year)),
        ("Alpha".into(), album("r2", "Newest", Some(&recent), year)),
        ("Alpha".into(), upload),
        (
            "Alpha".into(),
            album("r3", "Ancient", Some(&long_ago), year - 1),
        ),
        // Only a year from the site: the day is read from the release.
        (
            "Alpha".into(),
            album(&format!("r4-dated-{older}"), "Looked up", None, year),
        ),
        ("Alpha".into(), album("r5", "No day", None, year)),
    ];
    let v = a.settled("/releases").await;
    assert_eq!(titles(&v), ["Newest", "Looked up", "Older", "No day"]);
    assert_eq!(v["items"][1]["date"], json!(older));
    assert_eq!(v["items"][3]["date"], Value::Null);
    assert_eq!(v["items"][0]["reason"], "You have a song by them");
    // The first look marks nothing as just found.
    assert!(v["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["just_found"] == false && i["have"] == false));

    let key = v["items"][0]["key"].clone();
    let body = json!({"key": key, "hidden": true});
    let (status, _) = a.call("POST", "/releases/hide", Some(body)).await;
    assert_eq!(status, 204);
    a.db.conn()
        .execute(
            "INSERT INTO tracks (source, title, artist, album) VALUES ('local', 'T', 'Alpha', 'Older')",
            [],
        )
        .unwrap();
    let v = a.settled("/releases").await;
    assert_eq!(titles(&v), ["Looked up", "Older", "No day"]);
    assert_eq!(v["items"][1]["have"], true);
}
