#include "ame_ui.h"

#include <cassert>
#include <cstring>
#include <iostream>

int main() {
    // Keep the smoke host aligned with the current C ABI declared by AmeUI.
    assert(ame_ui_abi_version() == 2);
    const char *source = R"AME(app Counter {
      window { title: "Embedded" size: 800, 600 min_size: 400, 300 }
      bind count: Int = 0;
      bind status: String = "ready";
      bind done: Bool = false;
      view { VStack(spacing: 8) { Text("Count: {count}") Text("{status}") Button("Add", action: increment) } }
      action increment;
    })AME";

    char *error = nullptr;
    AmeRuntime *runtime = ame_runtime_new(source, &error);
    if (!runtime) {
        std::cerr << (error ? error : "compile failed") << '\n';
        ame_string_free(error);
        return 1;
    }

    char *name = ame_runtime_app_name(runtime);
    assert(name && std::strcmp(name, "Counter") == 0);
    ame_string_free(name);
    int64_t count = -1;
    assert(ame_runtime_get_int(runtime, "count", &count) == 1 && count == 0);
    int32_t done = -1;
    assert(ame_runtime_get_bool(runtime, "done", &done) == 1 && done == 0);
    assert(ame_runtime_set_bool(runtime, "done", 1, &error) == 1 && error == nullptr);
    assert(ame_runtime_get_bool(runtime, "done", &done) == 1 && done == 1);
    char *status = ame_runtime_get_string(runtime, "status");
    assert(status && std::strcmp(status, "ready") == 0);
    ame_string_free(status);
    assert(ame_runtime_set_string(runtime, "status", "updated", &error) == 1);
    status = ame_runtime_get_string(runtime, "status");
    assert(status && std::strcmp(status, "updated") == 0);
    ame_string_free(status);
    char *window = ame_runtime_window_json(runtime);
    assert(window && std::strstr(window, "Embedded"));
    ame_string_free(window);
    assert(ame_runtime_invoke(runtime, "increment", &error) == 1);
    assert(error == nullptr);
    char *action = ame_runtime_next_action(runtime);
    assert(action && std::strcmp(action, "increment") == 0);
    ame_string_free(action);
    assert(ame_runtime_get_int(runtime, "count", &count) == 1 && count == 0);
    assert(ame_runtime_set_int(runtime, "count", 1, &error) == 1);
    assert(error == nullptr);
    assert(ame_runtime_get_int(runtime, "count", &count) == 1 && count == 1);
    char *tree = ame_runtime_view_json(runtime);
    assert(tree && std::strstr(tree, "Count: 1"));
    ame_string_free(tree);
    assert(ame_runtime_invoke(runtime, "missing", &error) == 0);
    assert(error && std::strstr(error, "unknown action"));
    ame_string_free(error);
    // The shared error slot must hold null or an Ame-owned string on the next
    // call (the next call releases the previous value); see ame_ui.h.
    error = nullptr;
    ame_runtime_free(runtime);

    const char *controls = R"AME(app Controls {
      theme dark;
      window { title: "Controls" size: 800, 600 min_size: 400, 300 }
      record Result { id: Int; label: String; }
      bind results: List<Result> = [];
      bind query: String = "";
      bind archived: Bool = false;
      action query_changed;
      action archived_changed;
      action open_result;
      view { VStack(spacing: 8) {
        TextField(query, "Search", action: query_changed)
        Checkbox("Include archived", archived, action: archived_changed)
        ForEach(results, result, key: id) {
          Button("{result.label}", action: open_result)
        }
      } }
    })AME";
    runtime = ame_runtime_new(controls, &error);
    assert(runtime && error == nullptr);
    assert(ame_runtime_theme(runtime) == 1);
    assert(ame_runtime_emit_text_change(runtime, "query_changed", "東京", &error) == 1);
    char *event = ame_runtime_next_event_json(runtime);
    assert(event && std::strstr(event, "query_changed") && std::strstr(event, "東京"));
    ame_string_free(event);
    assert(ame_runtime_emit_checkbox_change(runtime, "archived_changed", 1, &error) == 1);
    event = ame_runtime_next_event_json(runtime);
    assert(event && std::strstr(event, "archived_changed") && std::strstr(event, "true"));
    ame_string_free(event);
    assert(ame_runtime_set_string(runtime, "query", "Ame", &error) == 1);
    assert(ame_runtime_set_binding_json(runtime, "results",
        R"JSON([{"id":9,"label":"Fonts"},{"id":3,"label":"Keyboard"}])JSON", &error) == 1);
    assert(error == nullptr);
    assert(ame_runtime_set_binding_json(runtime, "results",
        R"JSON([{"id":"wrong","label":"Rejected"}])JSON", &error) == 0);
    assert(error && std::strstr(error, "List<Result>"));
    ame_string_free(error);
    error = nullptr;
    char *updated_tree = ame_runtime_view_json(runtime);
    assert(updated_tree && std::strstr(updated_tree, "Ame") && std::strstr(updated_tree, "Fonts"));
    ame_string_free(updated_tree);
    ame_runtime_free(runtime);
    return 0;
}
