# Minerva IDE 0.3.1

- Updated the OpenIDEA foundation through upstream commit `43c8699be` (December 1, 2026), including v0.1.55, v0.1.56 and subsequent main-branch fixes.
- Added automatic changed-file summaries after completed agent replies, with line totals, an expandable file list and links to the turn diff.
- Fixed Markdown file links containing heading anchors, including non-ASCII headings.
- Added global plugin user settings, protected credential fields and grouped plugin tool windows.
- Added the standalone East Express 0.1.6 plugin: project environments, current process inventory, production tasks and 16 OE website tools for documentation, search, hotfixes and query results.
- Added hotfix planning/submission and SELECT delivery receipts, bounded read caches and reusable in-memory website sessions.
- Separated plugin services, models, file formats, transport and persistence across website, environment and task modules.
- Fixed Minerva transcript updates that replace or remove previously streamed text.
- Integrated upstream memory-file controls and interrupted-session recovery while preserving Minerva delegation and workspace-write isolation.

Windows x64: install the `setup.exe` asset. Automatic updates use the existing Minerva signing key and update channel.

East Express: install `minerva.east-express-0.1.6.oiplugin` from this release in Settings → Plugins. Website authentication requires the updated IDE host included in this release.
