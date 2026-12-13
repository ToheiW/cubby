# 03: Extended Office thumbnail support

**What to build:** Show a saved Office preview when native thumbnailing fails. Follow the parent iOS file previews spec.

**Blocked by:** 01 Lazy Library thumbnails

**Status:** ready-for-agent

- [ ] Try native Word, PowerPoint and Excel previews first, including legacy formats.
- [ ] Read bounded embedded DOCX, PPTX and XLSX images on demand before showing a badge.
- [ ] Test missing, encrypted, malformed and valid documents and preserve Quick Look.
