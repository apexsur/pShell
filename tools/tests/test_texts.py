# SPDX-License-Identifier: AGPL-3.0-or-later
"""Run by tools/dev test."""

import unittest

import texts


class Found(unittest.TestCase):
	def setUp(self):
		self.all = texts.texts()

	def test_texts_that_begin_small_or_with_a_number(self):
		for t in ["in {} h {} min", "24-hour clock", "10 min before", "{} was told to end"]:
			self.assertIn(t, self.all)

	def test_no_words_that_only_a_search_reads(self):
		# What a search in Settings also finds.
		self.assertNotIn("wifi cellular internet airplane", self.all)
