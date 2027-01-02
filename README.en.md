<p align="center">
  <img src="docs/media/cover.png" width="100%" alt="Ded Pihto · DPFM">
</p>
<h1 align="center">A file manager for Linux and Wayland</h1>
<p align="center">
  <a href="DEVELOPMENT.md">Developer guide (RU)</a> · <a href="docs/implementation/KNOWN_ISSUES.md">Known issues (RU)</a> · <a href="README.md">Русский</a>
</p>

> [!WARNING]
> **Under development. Not ready for daily or production use.**
> Test on disposable copies. Never use this build to move or delete the only copy of important files.

**DPFM (Ded Pihto File Manager)** is a standalone Rust and Qt Quick file manager for Linux. Browse in two panes, compare directories, find duplicates and preview files. It runs without the hics shell.

[Build and package instructions (RU)](BUILD.md)

[![Icon view with sample folders](docs/media/grid.png)](docs/media/grid.png)

Switch to the list to compare sizes and dates, or press **Ctrl+4** to explore nested folders in the tree. Both screenshots show the running application with sample data.

[![List view of the same folder](docs/media/list.png)](docs/media/list.png)

## Try it with a disposable file

Open properties with **Alt+Enter**, rename the file with **F2**, then press **Delete** to move it to Trash. Click **Restore from Trash** or press **Ctrl+Z** to undo that operation.

## Run from source

Prepare the [build dependencies](DEVELOPMENT.md) and use a separate test account in a Wayland session. From the repository root run

```bash
cargo run --locked -p dpfm-app
```

[Core crates](crates) · [Qt Quick interface](qml/Dpfm) · [Specification (RU)](docs/spec/README.md) · [GPL-3.0-or-later](LICENSE)
