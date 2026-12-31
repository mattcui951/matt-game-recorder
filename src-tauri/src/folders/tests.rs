use super::*;
use crate::core::enforce_limits;
use crate::library::{Library, Recording};
use chrono::Duration;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// Two recording folders in a temporary folder, removed when dropped.
struct Two {
    root: PathBuf,
    main: PathBuf,
    second: PathBuf,
    library: Library,
}

impl Drop for Two {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Two {
    fn new() -> Two {
        let root = std::env::temp_dir().join(format!("mgr-folders-{}", uuid::Uuid::new_v4().simple()));
        let (main, second) = (root.join("main"), root.join("second"));
        std::fs::create_dir_all(main.join("Projects")).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let library = Library::with_folders(main.clone(), vec![second.clone()]);
        Two { root, main, second, library }
    }

    /// A match `age` hours ago in `folder`.
    fn add(&self, folder: &Path, age: i64) -> Recording {
        let mut s = self.library.create_session_in(folder, "League of Legends", "Match 01", "match", Local::now() - Duration::hours(age)).unwrap();
        s.ended_at = Some(s.started_at + Duration::minutes(30));
        self.library.save_session(&s).unwrap();
        let file = s.dir.join("Match 01.mp4");
        std::fs::write(&file, vec![0u8; MIB as usize]).unwrap();
        self.library.add_file(&s, "match", "Match 01", &file, vec![], vec![], None).unwrap()
    }
}

/// Every file below `dir` with its bytes.
fn listing(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            v.extend(listing(&e.path()));
        } else {
            v.push((e.path(), std::fs::read(e.path()).unwrap()));
        }
    }
    v.sort();
    v
}

#[test]
fn the_order_of_use_starts_with_the_chosen_folder() {
    let mut s = Settings::default();
    s.storage.media_folder = "a".into();
    s.storage.extra_folders = vec!["b".into(), "c".into()];
    assert_eq!(in_order(&s.storage), ["a", "b", "c"].map(PathBuf::from));
    s.storage.record_first = "c".into();
    assert_eq!(in_order(&s.storage), ["c", "a", "b"].map(PathBuf::from));
    assert_eq!(all(&s.storage), ["a", "b", "c"].map(PathBuf::from));
}

#[test]
fn the_first_folder_with_room_else_the_oldest_match_else_the_most_room() {
    let at = |h| Some(Local::now() - Duration::hours(h));
    let c = |left, free, oldest| Candidate { left: Some(left), free: Some(free), oldest, ready: true };
    assert_eq!(choose(&[c(1, 9, None), c(2, 3, None), c(9, 99, None)]), 1);
    assert_eq!(choose(&[c(1, 9, at(5)), c(0, 3, at(50))]), 1, "the oldest deletable match");
    assert_eq!(choose(&[c(1, 3, None), c(0, 9, None)]), 1, "the most room");
    assert_eq!(choose(&[c(1, 9, None), c(1, 9, None)]), 0, "a tie goes to the earlier one");
    assert_eq!(choose(&[Candidate { left: None, free: None, oldest: None, ready: true }, c(9, 9, None)]), 0, "unknown stops nothing");
    assert_eq!(choose(&[Candidate { left: Some(2), free: Some(1), oldest: None, ready: false }, c(2, 9, None)]), 1, "two small matches, but no start");
}

#[test]
fn with_every_folder_full_only_deleting_looks_for_old_matches() {
    let folders = [std::env::temp_dir().join("mgr-full-a"), std::env::temp_dir().join("mgr-full-b")];
    // Two old matches of 1 GiB in each; the first folder's are the newer ones.
    let all = crate::space::tests::on_paper(&[folders[0].as_path(), folders[1].as_path()], 2, GIB, "match");
    let mut all = all;
    for s in &mut all.sessions {
        if s.id.starts_with("mgr-full-b") {
            s.started_at -= Duration::days(1);
        }
    }
    let free = |f: &Path| Some(space::FLOOR + if f == folders[0] { 2 * GIB - MIB } else { 3 * GIB / 2 });
    let protected: &[String] = &[];
    for when_low in ["warn", "smaller", "highlights", "deleteOldest"] {
        let mut s = Settings::default();
        (s.video.fps, s.video.resolution) = (60, 1080);
        s.storage.when_low = when_low.into();
        s.games.lol.capture_mode = "match".into();
        let may_delete = (when_low == "deleteOldest").then_some(protected);
        // Deleting by itself goes where the oldest match is; otherwise the most room wins.
        assert_eq!(pick(&all, &s, &folders, may_delete, None, None, false, free), usize::from(may_delete.is_some()), "{when_low}");
    }
}

#[test]
fn each_drive_is_counted_once() {
    let folders = [(PathBuf::from("d/a"), Some(3)), (PathBuf::from("d/b"), Some(3)), (PathBuf::from("e"), Some(5))];
    let drive = |p: &Path| p.iter().next().unwrap().to_string_lossy().into_owned();
    assert_eq!(once_by(&folders, drive), [Some(3), Some(5)]);
    assert_eq!(once_by(&folders[..2], drive), [Some(3)]);
    let two = Two::new();
    assert_eq!(total_left(&[(two.main.clone(), Some(4)), (two.second.clone(), Some(4))]), Some(4), "one real drive");
    assert_eq!(total_left(&[(two.main.clone(), None)]), None);
}

#[test]
fn delete_restore_and_purge_stay_in_the_recordings_own_folder() {
    let two = Two::new();
    for folder in [&two.main, &two.second] {
        let r = two.add(folder, 5);
        two.library.soft_delete(&r.id).unwrap();
        let gone = two.library.recording(&r.id).unwrap();
        assert!(gone.path().starts_with(folder.join("Recently Deleted")) && gone.path().exists());
        two.library.restore(&r.id).unwrap();
        assert_eq!(two.library.recording(&r.id).unwrap().path(), r.path());
        two.library.soft_delete(&r.id).unwrap();
        two.library.purge(&r.id).unwrap();
        assert!(!r.dir.exists() && two.library.recording(&r.id).is_none());
    }
    // The UI's paths mark the extra folder.
    let (a, b) = (two.add(&two.main, 2), two.add(&two.second, 1));
    let view = two.library.view();
    let rel = |id: &str| view.recordings.iter().find(|r| r.id == id).unwrap().rel_dir.clone();
    assert!(rel(&a.id).starts_with("League of Legends/") && rel(&b.id).starts_with("@1/League of Legends/"));
}

#[test]
fn a_copy_in_a_later_folder_is_left_alone() {
    let two = Two::new();
    let r = two.add(&two.main, 5);
    let copy = two.second.join(r.dir.strip_prefix(&two.main).unwrap());
    std::fs::create_dir_all(&copy).unwrap();
    for e in std::fs::read_dir(&r.dir).unwrap().flatten() {
        std::fs::copy(e.path(), copy.join(e.file_name())).unwrap();
    }
    let before = listing(&two.second);
    two.library.reload();
    assert_eq!(two.library.snapshot().recordings.len(), 1);
    assert_eq!(two.library.recording(&r.id).unwrap().dir, r.dir);
    assert_eq!(two.library.enforce_limit(0, &[]), 1);
    assert_eq!(listing(&two.second), before);
}

#[test]
fn a_folder_that_goes_and_comes_back_is_not_changed() {
    let two = Two::new();
    two.add(&two.main, 5);
    let there = two.add(&two.second, 30);
    let part = two.library.create_session_in(&two.second, "League of Legends", "Match 02", "match", Local::now()).unwrap();
    std::fs::write(part.dir.join("Match 02.part.mp4"), b"fragments").unwrap();
    let before = (listing(&two.main), listing(&two.second));
    let away = two.root.join("away");
    std::fs::rename(&two.second, &away).unwrap();

    // Missing at start.
    let library = Library::with_folders(two.main.clone(), vec![two.second.clone()]);
    assert_eq!((library.snapshot().recordings.len(), library.reconnected()), (1, None));
    library.recover_partials();
    library.renumber_all();
    assert!(!two.second.exists(), "never made again");
    assert_eq!((listing(&two.main), listing(&away).len()), (before.0.clone(), before.1.len()));

    std::fs::rename(&away, &two.second).unwrap();
    assert_eq!(library.reconnected(), Some(vec![two.second.clone()]));
    library.reload();
    assert!(library.recording(&there.id).is_some());
    assert_eq!((listing(&two.main), listing(&two.second)), before);

    // Vanishing while the app runs.
    std::fs::rename(&two.second, &away).unwrap();
    assert_eq!(library.reconnected(), Some(vec![]));
    library.reload();
    assert!(library.recording(&there.id).is_none() && !two.second.exists());
    std::fs::rename(&away, &two.second).unwrap();
    assert_eq!((listing(&two.main), listing(&two.second)), before);
    // Its crash leftover is finished when it is back.
    library.reload();
    assert_eq!(library.recover_partials_in(std::slice::from_ref(&two.second)), 0, "too broken to rewrite");
}

#[test]
fn a_missing_main_folder_means_nothing_is_deleted_and_removing_a_folder_deletes_nothing() {
    let two = Two::new();
    two.add(&two.second, 5);
    let before = listing(&two.second);
    two.library.set_extra(Vec::new());
    assert!(two.library.snapshot().recordings.is_empty());
    assert_eq!(listing(&two.second), before, "removing deletes nothing");
    two.library.set_extra(vec![two.second.clone()]);
    std::fs::remove_dir_all(&two.main).unwrap();
    two.library.reload();
    assert!(!two.main.exists(), "a main folder that is gone stays gone");
    assert_eq!(crate::editor::list(&two.main).len(), 0);
    assert!(!two.main.exists() && crate::editor::known_protected_ids(&two.main).is_none());
}

#[test]
fn without_a_projects_folder_the_limits_and_deleting_still_run() {
    let fresh = |with: &str| {
        let two = Two::new();
        std::fs::remove_dir_all(two.main.join("Projects")).unwrap();
        // Two old matches and three newer ones.
        for age in [1000, 990, 3, 2, 1] {
            two.add(&two.main, age);
        }
        if with == "broken project" {
            std::fs::create_dir_all(two.main.join("Projects")).unwrap();
            std::fs::write(two.main.join("Projects/broken.json"), b"{").unwrap();
        }
        two
    };
    let live = |two: &Two| two.library.snapshot().recordings.iter().filter(|r| r.deleted_at.is_none()).count();
    let age = Storage { age_limit_enabled: true, age_limit_months: 1, mode: "manual".into(), ..Settings::default().storage };
    let size = Storage { age_limit_enabled: false, mode: "auto".into(), limit_gb: 0, ..Settings::default().storage };
    // What `Core::make_room` does: nothing unless the projects are known.
    let delete_oldest = |two: &Two| {
        let protected = crate::editor::known_protected_ids(&two.main)?;
        let now = space::Figures { free: None, estimate: MIB, left: None, level: space::Level::Ok, reserve: MIB, full_match: MIB };
        let free = space::required(None) + 256 * MIB - MIB;
        let measure = || Some(free + MIB * (5 - two.library.snapshot().recordings.len()) as u64);
        Some(space::make_room(&two.library, &two.main, &now, free, measure, &protected, None, false))
    };

    let two = fresh("nothing");
    assert_eq!(enforce_limits(&two.library, &age), 2, "age limit");
    assert_eq!(enforce_limits(&two.library, &size), 3, "size limit");
    let two = fresh("nothing");
    assert_eq!(delete_oldest(&two), Some(1), "deleteOldest");
    assert_eq!(live(&two), 4);

    let two = fresh("broken project");
    assert_eq!((enforce_limits(&two.library, &age), enforce_limits(&two.library, &size), delete_oldest(&two)), (0, 0, None));
    assert_eq!(live(&two), 5);

    // The second folder has matches the limits could reach, but the main folder is gone.
    let two = fresh("nothing");
    two.add(&two.second, 1000);
    std::fs::remove_dir_all(&two.main).unwrap();
    two.library.reload();
    assert_eq!((enforce_limits(&two.library, &age), enforce_limits(&two.library, &size), delete_oldest(&two)), (0, 0, None));
    assert_eq!(live(&two), 1);
}
