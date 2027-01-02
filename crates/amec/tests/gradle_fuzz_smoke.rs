//! Deterministic mutation sweep over the direct-APK `build.gradle.kts` and
//! `AndroidManifest.xml` config readers: malformed external project files
//! must yield default values, never panic.

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}

fn mutate(rng: &mut Rng, source: &[u8]) -> Vec<u8> {
    let mut bytes = source.to_vec();
    if bytes.is_empty() {
        bytes.extend_from_slice(b"namespace = \"dev.ameui.app\"");
    }
    let mutations = 1 + rng.below(3);
    for _ in 0..mutations {
        match rng.below(5) {
            0 if !bytes.is_empty() => {
                let index = rng.below(bytes.len());
                bytes[index] = rng.next() as u8;
            }
            1 => {
                let index = rng.below(bytes.len() + 1);
                let alphabet: &[u8] = b"{}()[]\"=<> \t\n./:-_0123456789";
                bytes.insert(index, alphabet[rng.below(alphabet.len())]);
            }
            2 => {
                if !bytes.is_empty() {
                    let index = rng.below(bytes.len());
                    bytes.remove(index);
                }
            }
            3 => {
                let keep = rng.below(bytes.len());
                bytes.truncate(keep);
            }
            _ => {
                let start = rng.below(bytes.len());
                let end = (start + 1 + rng.below(32)).min(bytes.len());
                let slice = bytes[start..end].to_vec();
                bytes.extend_from_slice(&slice);
            }
        }
    }
    bytes
}

#[test]
fn gradle_and_manifest_parsers_never_panic_on_mutated_input() {
    let seeds: Vec<&[u8]> = vec![
        b"android {\n    namespace = \"dev.example.demo\"\n    defaultConfig {\n        applicationId = \"com.example.app\"\n        minSdk = 26\n        targetSdk = 36\n        versionCode = 7\n        versionName = \"2.3.1\"\n        ndk {\n            abiFilters += listOf(\"arm64-v8a\", \"x86_64\")\n        }\n    }\n}\n",
        b"<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <application>\n        <activity android:name=\"dev.ameui.starter.MainActivity\" android:exported=\"true\">\n        </activity>\n    </application>\n</manifest>\n",
    ];
    let mut rng = Rng(0x6D1A_DE00_0ACE_0004);
    let mut iterations = 0u64;
    for _ in 0..2_000 {
        iterations += 1;
        let seed = seeds[rng.below(seeds.len())];
        let candidate = mutate(&mut rng, seed);
        let source = String::from_utf8_lossy(&candidate);
        let probe = std::panic::catch_unwind(|| {
            let config = amec::direct_apk_config::parse_gradle_kts(&source);
            let _ = config.package.len();
            let _ = amec::direct_apk_config::parse_manifest_activity(&source);
        });
        assert!(
            probe.is_ok(),
            "the direct-APK config parser panicked on mutated input"
        );
    }
    assert_eq!(iterations, 2_000);
}
