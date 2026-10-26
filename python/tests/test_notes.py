import sys
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "python"))
sys.path.insert(0, str(ROOT / "examples"))

from ame_ui import Action, build_tree  # noqa: E402
from python_notes import Note, NotesModel  # noqa: E402


def find_kind(node, kind):
    if node["kind"]["type"] == kind:
        yield node
    for child in node["children"]:
        yield from find_kind(child, kind)


class NotesModelTests(unittest.TestCase):
    def make_model(self):
        first = Note("one", "Planning", "Ship the first version")
        second = Note("two", "Shopping", "Buy tea")
        return NotesModel([first, second], selected_id="one")

    def test_tree_uses_keyed_note_identity_and_named_actions(self):
        model = self.make_model()
        tree = build_tree(model.build_view())
        collections = list(find_kind(tree["root"], "for_each"))
        self.assertEqual(len(collections), 1)
        rows = collections[0]["children"]
        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[0]["identity"]["segments"][-1]["kind"], "key")
        self.assertEqual(rows[0]["identity"]["segments"][-1]["value"]["value"], "one")

    def test_create_select_edit_search_and_delete(self):
        model = self.make_model()
        self.assertTrue(model.handle(Action(0, "notes.create", None)))
        created_id = model.selected_id
        self.assertIsNotNone(created_id)
        self.assertEqual(model.selected.title, "")

        self.assertTrue(model.handle(Action(1, "notes.title.changed", "New plan")))
        self.assertTrue(model.handle(Action(2, "notes.body.changed", "Prepare release")))
        self.assertTrue(model.handle(Action(3, "notes.select.two", None)))
        self.assertEqual(model.selected.title, "Shopping")
        self.assertTrue(model.handle(Action(4, "notes.search.changed", "release")))
        self.assertEqual([note.id for note in model.visible_notes()], [created_id])
        self.assertTrue(model.handle(Action(5, "notes.search.changed", "")))
        self.assertTrue(model.handle(Action(6, "notes.select.one", None)))
        self.assertTrue(model.handle(Action(7, "notes.delete", None)))
        self.assertNotIn("one", [note.id for note in model.notes])
        self.assertEqual(model.selected_id, "two")

    def test_invalid_actions_and_value_types_do_not_mutate_model(self):
        model = self.make_model()
        self.assertFalse(model.handle(Action(0, "notes.title.changed", True)))
        self.assertFalse(model.handle(Action(1, "notes.select.missing", None)))
        self.assertEqual(model.selected.title, "Planning")

    def test_theme_toggle_changes_host_palette_choice(self):
        model = self.make_model()
        self.assertFalse(model.dark)
        self.assertTrue(model.handle(Action(0, "notes.theme.toggle", None)))
        self.assertTrue(model.dark)
        tree = build_tree(model.build_view())
        labels = [node["kind"].get("value", {}).get("label") for node in find_kind(tree["root"], "button")]
        self.assertIn("Light appearance", labels)


if __name__ == "__main__":
    unittest.main()
