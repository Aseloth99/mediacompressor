"""Boyut siniri (core/target_size): ayar degerleri, hedef baytlari ve video plani (Qt'siz, ffmpeg'siz)."""

from __future__ import annotations

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import _support  # noqa: E402,F401

from src.core import target_size as ts  # noqa: E402


class SettingValueTests(unittest.TestCase):
    def test_presets_are_the_sites_limits(self) -> None:
        self.assertEqual(ts.target_bytes("discord"), 10_000_000)
        self.assertEqual(ts.target_bytes("email"), 20_000_000)
        self.assertEqual(ts.target_bytes("whatsapp"), 64_000_000)
        self.assertEqual(list(ts.TARGET_PRESETS), ["discord", "email", "whatsapp"], "menüde küçükten büyüğe")

    def test_off_and_garbage_mean_no_limit(self) -> None:
        for value in (None, "", "off", "OFF", "kapalı", "abc", "-5", "0", "99999mb", "0.01"):
            with self.subTest(value=value):
                self.assertEqual(ts.normalize_setting(value), ts.OFF)
                self.assertIsNone(ts.target_bytes(value))

    def test_custom_values_in_mb_and_kb(self) -> None:
        self.assertEqual(ts.custom_mb("7.5mb"), 7.5)
        self.assertEqual(ts.custom_mb("7,5"), 7.5, "Türkçe ondalık virgül")
        self.assertEqual(ts.custom_mb("500KB"), 0.5)
        self.assertEqual(ts.custom_mb(" 25 MB "), 25.0)
        self.assertEqual(ts.normalize_setting("8.25MB"), "8.25mb")
        self.assertEqual(ts.target_bytes("8.25mb"), 8_250_000)
        self.assertEqual(ts.target_bytes("500kb"), 500_000)
        self.assertIsNone(ts.custom_mb("0.04"), "50 KB'tan küçük olmaz")
        self.assertIsNone(ts.custom_mb("4001"))

    def test_format_target(self) -> None:
        self.assertEqual(ts.format_target(10_000_000), "10 MB")
        self.assertEqual(ts.format_target(7_500_000), "7.5 MB")
        self.assertEqual(ts.format_target(500_000), "500 KB")
        self.assertEqual(ts.format_target(64_000_000), "64 MB")


class VideoPlanTests(unittest.TestCase):
    def plan(self, target_mb: float, seconds: float, **kw):
        args = dict(codec="h264", audio_streams=1, audio_kbps=128, width=1920, height=1080, src_fps=30.0)
        args.update(kw)
        return ts.plan_video(int(target_mb * ts.MB), seconds, **args)

    def test_budget_fits_with_safety_and_overhead(self) -> None:
        plan = self.plan(10, 30)
        total_bits = (plan.video_kbps + plan.audio_kbps) * 1000 * 30
        self.assertLess(total_bits / 8, 10_000_000 * ts.SAFETY, "kap payı ve güvenlik payı düşülür")
        self.assertGreater(total_bits / 8, 10_000_000 * 0.9, "hedef boşa harcanmaz")

    def test_resolution_follows_bitrate_ladder(self) -> None:
        self.assertIsNone(self.plan(20, 30).max_width, "~5 Mbps: kullanıcının sınırı (yok)")
        self.assertEqual(self.plan(10, 25, width=3840, height=2160).max_width, 1920, "~2,9 Mbps: 4K -> 1080p")
        self.assertIsNone(self.plan(10, 25).max_width, "1080p kaynak zaten bu basamakta")
        self.assertEqual(self.plan(10, 30).max_width, 1280, "~2,4 Mbps: 720p")
        self.assertEqual(self.plan(10, 60).max_width, 854, "~1,1 Mbps: 480p")
        self.assertEqual(self.plan(10, 120).max_width, 640)
        self.assertEqual(self.plan(10, 240).max_width, 426)

    def test_user_limit_is_never_exceeded(self) -> None:
        self.assertEqual(self.plan(64, 30, max_width=1280).max_width, 1280)
        self.assertEqual(self.plan(10, 60, max_width=640).max_width, 640)

    def test_smaller_source_is_not_upscaled(self) -> None:
        plan = self.plan(10, 120, width=640, height=360)
        self.assertIsNone(plan.max_width, "kaynak zaten merdivenin altında")

    def test_portrait_video_limits_the_long_edge(self) -> None:
        plan = self.plan(10, 30, width=1080, height=1920)
        self.assertEqual(plan.max_width, 720, "dikey 1080x1920 -> 720x1280")
        rotated = self.plan(10, 30, width=1920, height=1080, rotation=-90)
        self.assertEqual(rotated.max_width, 720, "telefonda dikey çekim: döndürme etiketiyle")
        upside_down = self.plan(10, 30, width=1920, height=1080, rotation=180)
        self.assertEqual(upside_down.max_width, 1280)

    def test_sixty_fps_is_halved_only_when_bits_are_tight(self) -> None:
        self.assertEqual(self.plan(10, 30, src_fps=60.0).fps, 30.0)
        self.assertIsNone(self.plan(64, 10, src_fps=60.0).fps, "bol bit: kaynağın 60 fps'si kalır")
        self.assertIsNone(self.plan(10, 30, src_fps=30.0).fps)
        self.assertEqual(self.plan(10, 30, src_fps=60.0, fps=24).fps, 24, "kullanıcının sınırı korunur")

    def test_frame_rate_is_halved_from_the_source_rate(self) -> None:
        self.assertEqual(self.plan(10, 30, src_fps=50.0).fps, 25.0)
        self.assertEqual(self.plan(10, 30, src_fps=59.94).fps, 29.97)
        self.assertEqual(self.plan(10, 30, src_fps=120.0).fps, 30.0)
        self.assertEqual(self.plan(10, 30, src_fps=240.0).fps, 30.0)
        self.assertEqual(self.plan(10, 30, src_fps=48.0).fps, 24.0)

    def test_users_lower_audio_bitrate_is_respected(self) -> None:
        self.assertEqual(self.plan(10, 300, audio_kbps=32).audio_kbps, 32)
        self.assertLess(ts.minimum_bytes(600, 1, 30, audio_kbps=32), ts.minimum_bytes(600, 1, 30))

    def test_codec_efficiency_keeps_more_pixels(self) -> None:
        h264 = self.plan(10, 60)
        av1 = self.plan(10, 60, codec="av1")
        self.assertEqual(h264.max_width, 854)
        self.assertEqual(av1.max_width, 1280, "AV1 aynı bitle daha büyük çözünürlük taşır")

    def test_short_clip_is_not_inflated(self) -> None:
        plan = self.plan(20, 5)
        self.assertTrue(plan.capped)
        ceiling = 1920 * 1080 * 30 * ts.BPP_CEILING["h264"] / 1000
        self.assertLessEqual(plan.video_kbps, ceiling + 1)

    def test_audio_shrinks_with_the_budget(self) -> None:
        self.assertEqual(self.plan(64, 30).audio_kbps, 128)
        self.assertEqual(self.plan(10, 120).audio_kbps, 96)
        self.assertEqual(self.plan(10, 300, audio_kbps=192).audio_kbps, 64)
        self.assertEqual(self.plan(10, 60, audio_streams=0).audio_kbps, 0)

    def test_too_small_target_returns_none_with_minimum(self) -> None:
        self.assertIsNone(self.plan(1, 600))
        minimum = ts.minimum_bytes(600, 1, 30)
        self.assertIsNotNone(ts.plan_video(minimum + 50_000, 600, codec="h264", audio_streams=1, audio_kbps=128))
        self.assertIsNone(ts.plan_video(int(minimum * 0.9), 600, codec="h264", audio_streams=1, audio_kbps=128))

    def test_unknown_size_still_plans(self) -> None:
        plan = ts.plan_video(10 * ts.MB, 60, codec="h264", audio_streams=1, audio_kbps=128)
        self.assertEqual(plan.max_width, 854, "boyut bilinmiyorsa yatay sayılır")

    def test_retry_bitrate_goes_below_the_measured_overshoot(self) -> None:
        self.assertEqual(ts.next_video_kbps(1000, 11_000_000, 10_000_000), int(1000 * 10 / 11 * ts.RETRY_MARGIN))
        self.assertLess(ts.next_video_kbps(1000, 0, 10), 1000)

    def test_display_size_and_kbps_parse(self) -> None:
        self.assertEqual(ts.display_size(1920, 1080, 90), (1080, 1920))
        self.assertEqual(ts.display_size(1920, 1080, -270), (1080, 1920))
        self.assertEqual(ts.display_size(1920, 1080, 180), (1920, 1080))
        self.assertIsNone(ts.display_size(None, 1080, 0))
        self.assertEqual(ts.parse_kbps("192k"), 192)
        self.assertEqual(ts.parse_kbps(None), 128)


if __name__ == "__main__":
    unittest.main()
