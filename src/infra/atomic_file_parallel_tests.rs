// Parallel write regression tests extracted from atomic_file.rs (#3157).
use super::*;

    use super::*;

    #[test]
    fn parallel_atomic_writes_with_same_stem_do_not_clobber_each_other() {
        let dir = std::env::temp_dir().join(format!(
            "ameui_atomic_write_parallel_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let json = dir.join("state.json");
        let txt = dir.join("state.txt");

        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    atomic_write(&json, b"json-body").unwrap();
                    atomic_write(&txt, b"txt-body").unwrap();
                });
            }
        });

        assert_eq!(std::fs::read(&json).unwrap(), b"json-body");
        assert_eq!(std::fs::read(&txt).unwrap(), b"txt-body");
        let _ = std::fs::remove_dir_all(&dir);
    }

