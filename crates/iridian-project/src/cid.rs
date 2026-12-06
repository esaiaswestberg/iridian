use std::{fs, io, path::Path};

use uuid::Uuid;

/// The id that this project's sACN streams are recognised by. It is created on first use and kept in
/// `.iridian/`, so that receivers see the same source after a restart. Copies of a project on other
/// machines get ids of their own, because `.iridian/` is not committed.
///
/// If it cannot be saved, a temporary id is returned along with the error.
pub fn sacn_cid(project: &Path) -> (Uuid, io::Result<()>) {
    let path = project.join(".iridian/sacn-cid");
    if let Ok(text) = fs::read_to_string(&path)
        && let Ok(cid) = Uuid::parse_str(text.trim())
        && !cid.is_nil()
    {
        return (cid, Ok(()));
    }
    let cid = Uuid::new_v4();
    let saved = fs::create_dir_all(project.join(".iridian"))
        .and_then(|()| fs::write(&path, format!("{cid}\n")));
    (cid, saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_is_kept_per_project() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (first, saved) = sacn_cid(a.path());
        saved.unwrap();
        assert_eq!(sacn_cid(a.path()).0, first);
        assert_ne!(sacn_cid(b.path()).0, first);
    }

    #[test]
    fn a_damaged_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".iridian")).unwrap();
        fs::write(dir.path().join(".iridian/sacn-cid"), "nonsense").unwrap();
        let (cid, saved) = sacn_cid(dir.path());
        saved.unwrap();
        assert_eq!(sacn_cid(dir.path()).0, cid);
    }

    #[test]
    fn an_id_is_returned_even_if_it_cannot_be_saved() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".iridian"), "a file, not a folder").unwrap();
        let (cid, saved) = sacn_cid(dir.path());
        assert!(!cid.is_nil());
        assert!(saved.is_err());
    }
}
