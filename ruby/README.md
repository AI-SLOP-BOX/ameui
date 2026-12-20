# AmeUI Ruby binding (stdlib `fiddle`)

Dependency-free Ruby wrapper over the AmeUI C ABI v2 (`include/ame_ui.h`), using Ruby's built-in `fiddle` and `json` libraries.

## Setup

Build the shared library first:

```sh
cargo build --lib
export AME_UI_LIB="$PWD/target/debug/libame_ui.so"   # .dylib on macOS, ame_ui.dll on Windows
```

## Example

```ruby
require_relative "lib/ame_ui"

rt = AmeUI::Runtime.new(<<~AME)
  app Counter {
    window { title: "Ruby" size: 640, 480 }
    bind count: Int = 0;
    bind gain: Float = 1.5;
    view { Text("Count: {count}") }
  }
AME

rt.set_int("count", 42)
puts rt.get_int("count")     # => 42
puts rt.get_float("gain")    # => 1.5
rt.close

canvas = AmeUI::Canvas.new(64, 64)
canvas.clear(0x0000_00FF)
cmds = AmeUI::DrawCmd.pack(AmeUI::DrawCmd::RECT, 0xFF00_00FF, 4, 4, 24, 24) +
       AmeUI::DrawCmd.pack(AmeUI::DrawCmd::CIRCLE_OUTLINE, 0x00FF_00FF, 40.5, 40.5, 10, 2)
canvas.submit_commands(cmds)
rgba = canvas.copy_rgba      # tightly packed RGBA8 String (64 * 64 * 4 bytes)
canvas.close
```

Note: this binding has not yet been wired into CI or runtime-tested on a Ruby interpreter in the sandbox.
