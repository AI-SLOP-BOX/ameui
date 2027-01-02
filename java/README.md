# AmeUI Java host adapter

Dependency-free Java client for the AmeUI JSON Lines host protocol
(`java/src/main/java/ui/ame/AmeHost.java`). It owns process and protocol
plumbing only — layout and rendering stay in the Rust runtime.

- Ready handshake validation (`PROTOCOL_VERSION`, `TREE_VERSION`)
- `AmeHost.start(command, initialTree)` / `AmeHost.startProgram(command)`
- `sendTree` / `sendTheme` / `sendBinding` / `sendAsset` / `failAsset`
- Bounded 8 MiB records and 128-level JSON values

## Quickstart

```java
import java.util.List;
import ui.ame.AmeHost;

try (AmeHost host = AmeHost.startProgram(List.of("./json_host", "--ame", "app.ame", "--headless"))) {
    System.out.println(host.next());          // ready / headless_frame
    host.sendBinding("query", "東京");
    host.sendTheme("dark");
    host.sendTheme("dark", "#E98245");        // optional host protocol v10 brand colour
}
```

## Build, test, and smoke

Requires a JDK 17+ (`javac` and `java` on `PATH`).

```sh
cargo build --example json_host
javac -d out java/src/main/java/ui/ame/*.java
java -cp out ui.ame.Example target/debug/examples/json_host examples/host_bound_controls.ame
```

Run the self-contained adapter guard tests (no JUnit needed):

```sh
javac -d out java/src/main/java/ui/ame/*.java java/src/test/java/ui/ame/AmeHostTest.java
java -cp out ui.ame.AmeHostTest
```

Expected output: `java-amehost-test-ok`.

The repo-wide `sh scripts/host_language_smoke.sh` builds and runs the Java
`Example` round trip alongside the Go and JavaScript adapters against the real
native runtime. `pom.xml` also provides a Maven build (`mvn -q compile`).

## Version and stability

- Host protocol **v10**, ViewTree schema **v80**. Version constants live in
  `AmeHost.java` and are checked by `scripts/check_adapter_versions.py`.
- Early integration contract, not a compatibility promise: the adapter is
  pre-1.0 (`0.1.0`) and may change between `0.y` releases. See
  [`docs/stability-policy.md`](../docs/stability-policy.md) and
  [`docs/host-adapters.md`](../docs/host-adapters.md).
