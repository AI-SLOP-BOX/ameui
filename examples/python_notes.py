"""Reference Notes app with Python-owned state and Ame UI's native host."""

from __future__ import annotations

import sys
from dataclasses import dataclass, field
from pathlib import Path
from uuid import uuid4


ROOT = Path(__file__).resolve().parents[1]
from host_runner import host_command

sys.path.insert(0, str(ROOT / "python"))

from ame_ui import (  # noqa: E402
    Action,
    JsonHost,
    aligned,
    build_tree,
    button,
    caption,
    for_each,
    hstack,
    keyed,
    scroll_view,
    text,
    text_area,
    text_field,
    title,
    vstack,
    parse_action,
)


@dataclass
class Note:
    id: str
    title: str
    body: str = ""


@dataclass
class NotesModel:
    notes: list[Note] = field(default_factory=list)
    selected_id: str | None = None
    query: str = ""
    dark: bool = False

    @classmethod
    def example(cls) -> NotesModel:
        first = Note(str(uuid4()), "Welcome to Ame UI", "This note is owned by Python.")
        second = Note(str(uuid4()), "Keyboard editing", "Search, select, and edit notes.")
        return cls(notes=[first, second], selected_id=first.id)

    @property
    def selected(self) -> Note | None:
        return next((note for note in self.notes if note.id == self.selected_id), None)

    def visible_notes(self) -> list[Note]:
        query = self.query.casefold().strip()
        if not query:
            return list(self.notes)
        return [
            note
            for note in self.notes
            if query in note.title.casefold() or query in note.body.casefold()
        ]

    def build_view(self):
        selected = self.selected
        list_rows = for_each(
            *(
                keyed(
                    button(
                        note.title or "Untitled",
                        f"notes.select.{note.id}",
                        tone="primary" if note.id == self.selected_id else "secondary",
                    ),
                    note.id,
                )
                for note in self.visible_notes()
            )
        )
        detail = (
            vstack(
                caption("SELECTED NOTE"),
                text_field(
                    selected.title,
                    "Title",
                    change_action_id="notes.title.changed",
                ),
                text_area(
                    selected.body,
                    "Write a note…",
                    height=320,
                    change_action_id="notes.body.changed",
                ),
            )
            if selected is not None
            else aligned("center", caption("Select a note or create one to get started."))
        )
        return vstack(
            title("Notes"),
            hstack(
                button("New Note", "notes.create", tone="primary"),
                button("Delete", "notes.delete", disabled=selected is None),
                button(
                    "Light appearance" if self.dark else "Dark appearance",
                    "notes.theme.toggle",
                    tone="secondary",
                ),
            ),
            text_field(self.query, "Search notes", change_action_id="notes.search.changed"),
            hstack(
                scroll_view(400, list_rows),
                detail,
            ),
            caption(f"{len(self.visible_notes())} notes"),
        )

    def handle(self, action: Action) -> bool:
        if action.action_id == "notes.theme.toggle":
            self.dark = not self.dark
            return True
        if action.action_id == "notes.create":
            note = Note(str(uuid4()), "", "")
            self.notes.insert(0, note)
            self.selected_id = note.id
            return True
        if action.action_id == "notes.delete":
            if self.selected is None:
                return False
            index = next(i for i, note in enumerate(self.notes) if note.id == self.selected_id)
            self.notes.pop(index)
            self.selected_id = self.notes[min(index, len(self.notes) - 1)].id if self.notes else None
            return True
        if action.action_id.startswith("notes.select."):
            note_id = action.action_id.removeprefix("notes.select.")
            if not any(note.id == note_id for note in self.notes):
                return False
            self.selected_id = note_id
            return True
        if action.action_id == "notes.search.changed":
            if not isinstance(action.value, str):
                return False
            self.query = action.value
            return True
        selected = self.selected
        if selected is None:
            return False
        if action.action_id == "notes.title.changed" and isinstance(action.value, str):
            selected.title = action.value
            return True
        if action.action_id == "notes.body.changed" and isinstance(action.value, str):
            selected.body = action.value
            return True
        return False


def run(model: NotesModel | None = None) -> int:
    model = model or NotesModel.example()
    with JsonHost(host_command(ROOT)) as host:
        host.send_tree(build_tree(model.build_view()))
        for event in host.events():
            if event.get("type") == "close_requested":
                break
            action = parse_action(event)
            if action is not None and model.handle(action):
                if action.action_id == "notes.theme.toggle":
                    host.send_theme("dark" if model.dark else "light")
                host.send_tree(build_tree(model.build_view()))
        return host.returncode or 0


if __name__ == "__main__":
    raise SystemExit(run())
