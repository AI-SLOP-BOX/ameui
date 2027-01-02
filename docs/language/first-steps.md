# First executable subset

Part of the [Ame language reference](../ame-language.md).

```ame
app Counter {
  window {
    title: "Ame Counter"
    size: 960, 640
    min_size: 520, 400
    titlebar: visible
    transparent: false
    always_on_top: false
  }
  theme light;

  bind count: Int = 0;
  bind query: String = "";
  bind include_archived: Bool = false;
  action increment;
  action query_changed;
  action archived_changed;
  shortcut Primary "N" action increment;

  view {
    VStack(spacing: 12) {
      Title("Ame Language")
      Text("Count: {count}")
      If(count > 0 && !include_archived) {
        Caption("There are active items")
      }
      If(Length(query) == 0 || count == 0) {
        Caption("Start by adding an item")
      }
      TextField(query, "Search…", action: query_changed)
      Checkbox("Include archived", include_archived, action: archived_changed)
      Button("Add", action: increment)
    }
  }
}
```

The host owns `count` and the behavior of `increment`. The UI compiler checks
the binding's declared type, lowers the named event to the shared tree, and
routes it back to the host. `state` and inline action blocks are also available
for small presentation-local interactions; they are not the place for domain
logic, I/O, or host services.

Presentation-local actions support `if`/`else` blocks for updating related UI
state together. Conditions must be `Bool`; branch assignments are evaluated
against the updates already made earlier in that action, and the resulting
state changes are committed as one action:

```ame
state is_ready: Bool = false;
state status: String = "Waiting";
state button_label: String = "Start";

action set_ready {
  is_ready = true;
  if is_ready {
    status = "Ready";
    button_label = "Run";
  } else {
    status = "Waiting";
    button_label = "Start";
  }
}
```

Expression trees are limited to 32,768 nodes and 128 nested levels. This also
bounds long flat operator chains before recursive type checking or evaluation.
String concatenation and rendered template output are each limited to 1 MiB;
larger results return a runtime diagnostic instead of growing without a bound.

App-wide shortcuts can target either a host action or a presentation-local
action. `Primary` means Command on macOS and Control on Windows/Linux. Modifier
matches are exact, and shortcuts are ignored while a text editor or IME owns
input:

```ame
action undo;
action redo;
shortcut Primary "Z" action undo;
shortcut Primary Shift "Z" action redo;
shortcut "Space" action toggle_playback;
menu "File" {
  item "Save" action save;
}
```

`menu` creates a native application menu group; each item references an
existing local or host action. The action identifier is also the stable menu
event identifier. The current desktop backend installs these groups on macOS
and Windows. The present Linux winit backend cannot attach GTK menu bars. Menu
groups are configured when the native window is created, so changing a locale
after startup does not yet relabel the OS menu.
