# Changelog

## Unreleased

- Scanning large folders is much faster, and folders that haven't changed are no longer worked through again at every start.

## 0.4.3

- With several Blenders open, you choose which one gets the assets. A Blender that isn't linked yet is pointed out instead of skipped.
- Projects can be renamed. The folder on disk keeps its name.
- "Send to any open Blender" now covers every installed Blender version.
- Dragging files or folders in now always copies them into the managed library. "Add folder" tracks a folder where it is.
- Fixed: removing a folder, or putting a split file back together, didn't wait for confirmation.
- Fixed: tags could be lost when files or texture folders were moved or renamed.
- Fixed: adding a parent folder dropped a folder's "don't send to Gemini" choice.
- Fixed: previews could fail for good after a drive was unplugged or the graphics driver restarted.
- Fixed: Blender lost its link after opening a file, and a slow start could lose the first send.
- Fixed: dragging out a `.gltf` or `.obj` left its textures and data files behind.
- Fixed: copying a folder skipped linked folders.
- Fixed: a model with only Blender's default object names could be split apart.
- Fixed: search was case-sensitive for accented letters, and views stopped at 5,000 assets.
