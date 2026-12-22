//! The webview can defer a localStorage write past an updater restart.
//! Store a bounded snapshot in the application's own directory. Model paths
//! are data only, never destinations for this command.
use std::path::Path;
use tauri::Manager;

#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) struct Recent {
    path: String,
    at: u64,
}

fn snapshot(dir: &Path, files: Option<Vec<Recent>>) -> std::io::Result<Option<Vec<Recent>>> {
    let path = dir.join("recent-files.json");
    if let Some(files) = files {
        if files.len() > 30
            || files.iter().any(|f| {
                f.path.len() > 16384
                    || f.path.contains('\0')
                    || !f.path.to_ascii_lowercase().ends_with(".sketchcraft")
            })
        {
            return Err(std::io::Error::other("Invalid recent files"));
        }
        std::fs::create_dir_all(dir)?;
        sketchcraft::safety::write_atomic(path, &serde_json::to_vec(&files)?)?;
        return Ok(Some(files));
    }
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[tauri::command(async)]
pub(crate) fn recent_files(
    app: tauri::AppHandle,
    files: Option<Vec<Recent>>,
) -> Result<Option<Vec<Recent>>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    snapshot(&dir, files).map_err(|e| e.to_string())
}

#[test]
fn missing_and_cleared_are_distinct_even_after_restart() {
    let temp = sketchcraft::safety::TempDir::new("sketchcraft-recents").unwrap();
    let dir = temp.path();
    assert!(snapshot(dir, None).unwrap().is_none());
    let file = || Recent {
        path: r"\\host\share\garden.sketchcraft".into(),
        at: 42,
    };
    snapshot(dir, Some(vec![file()])).unwrap();
    assert!(snapshot(dir, Some((0..31).map(|_| file()).collect())).is_err());
    assert_eq!(snapshot(dir, None).unwrap().unwrap()[0].path, file().path);
    snapshot(dir, Some(vec![])).unwrap();
    assert!(snapshot(dir, None).unwrap().unwrap().is_empty());
}
