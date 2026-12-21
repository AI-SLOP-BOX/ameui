import ctypes
import unittest

from ame_ui.native import (
    AME_DRAW_CIRCLE_OUTLINE,
    AME_DRAW_CLIP_POP,
    AME_DRAW_CLIP_PUSH,
    AME_DRAW_RECT,
    AME_DRAW_RECT_OUTLINE,
    AME_DRAW_ROUNDED_RECT_OUTLINE,
    AmeDrawCmd,
)


class NativeAbiLayoutTests(unittest.TestCase):
    def test_draw_cmd_is_32_bytes_with_expected_offsets(self) -> None:
        self.assertEqual(ctypes.sizeof(AmeDrawCmd), 32)
        self.assertEqual(AmeDrawCmd.kind.offset, 0)
        self.assertEqual(AmeDrawCmd.color_rgba.offset, 4)
        self.assertEqual(AmeDrawCmd.p.offset, 8)

    def test_draw_cmd_builders_populate_expected_fields(self) -> None:
        rect = AmeDrawCmd.rect(1.0, 2.0, 3.0, 4.0, 0xFF00_00FF)
        self.assertEqual(rect.kind, AME_DRAW_RECT)
        self.assertEqual(rect.color_rgba, 0xFF00_00FF)
        self.assertEqual(list(rect.p)[:4], [1.0, 2.0, 3.0, 4.0])

        outline = AmeDrawCmd.rect_outline(5.0, 6.0, 7.0, 8.0, 2.0, 0x00FF_00FF)
        self.assertEqual(outline.kind, AME_DRAW_RECT_OUTLINE)
        self.assertEqual(list(outline.p)[:5], [5.0, 6.0, 7.0, 8.0, 2.0])

        ring = AmeDrawCmd.circle_outline(10.5, 11.5, 4.0, 1.5, 0x0000_FFFF)
        self.assertEqual(ring.kind, AME_DRAW_CIRCLE_OUTLINE)
        self.assertEqual(list(ring.p)[:4], [10.5, 11.5, 4.0, 1.5])

        rr = AmeDrawCmd.rounded_rect_outline(2.0, 2.0, 20.0, 20.0, 6.0, 2.0, 0xFF88_00FF)
        self.assertEqual(rr.kind, AME_DRAW_ROUNDED_RECT_OUTLINE)
        self.assertEqual(list(rr.p), [2.0, 2.0, 20.0, 20.0, 6.0, 2.0])

        clip_in = AmeDrawCmd.clip_push(1.0, 2.0, 10.0, 12.0)
        self.assertEqual(clip_in.kind, AME_DRAW_CLIP_PUSH)
        self.assertEqual(list(clip_in.p)[:4], [1.0, 2.0, 10.0, 12.0])

        clip_out = AmeDrawCmd.clip_pop()
        self.assertEqual(clip_out.kind, AME_DRAW_CLIP_POP)


if __name__ == "__main__":
    unittest.main()
