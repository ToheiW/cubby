# iPhone preview verification

These manual checks remain open. Record the iPhone model, iOS version and build when running them. Use a test Vault.

## Loading and scrolling

- [ ] Open a cold Library with 2,000 eligible Assets under Instruments File Activity. Compare thumbnail-related source reads and metadata probes with the visible rows. With six visible, only those six should trigger preview work. Distinguish ordinary Vault loading and cache-directory maintenance from preview reads of source files.
- [ ] Scroll rapidly, then stop. Check that the new rows take priority, no wrong image flashes and skipped rows leave no queue. Repeat after sync and with a collapsed Asset Group.
- [ ] Relaunch offline. Check reuse of unchanged previews and refresh after replacing or removing a visible document.

## Content and actions

- [ ] Try Word, PowerPoint and Excel documents with and without saved previews, including a legacy document and a protected file. Confirm that tapping a badge still tries Quick Look on the original.
- [ ] Compare portrait worksheets and wide flashcards in light and dark mode, with large text and VoiceOver. Confirm separate preview and details actions, readable status and Theme, and no clipped slide or flashcard edges.
- [ ] Tap a Lesson and an Asset Group cover. Check disclosure, Print and one-tap playback. In Asset Detail verify Print eligibility and Already Made. In the Inbox use disposable items to verify preview, filing and trash.
- [ ] Start a song from Lesson Detail. Scroll, open the Prep Checklist and browse the Library and Inbox. Verify that one compact player stays visible and the last row remains reachable.
- [ ] While the song plays, open a PDF and an image in Quick Look. Scroll or zoom, then pause and resume without leaving the file. Check that Done returns to browsing with playback intact and that dismissing the player restores the preview space without closing the file.
