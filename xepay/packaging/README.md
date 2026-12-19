# `packaging/`

Recipes that turn a release into packages, in `src/`.

| File or folder | What it holds |
|---|---|
| `deb/` | Debian package: `build-deb.sh`, `control.in`, `postinst`, `prerm` |
| `rpm/xepay.spec` | RPM spec |
| `homebrew/xepay.rb` | Homebrew formula |
| `scoop/xepay.json` | Scoop manifest |
| `winget/` | WinGet manifests (three files) |
| `update-checksums.sh` | Writes the SHA-256 of a release into the manifests |

The version in these files is changed by `python3 scripts/src/bump-version.py X.Y.Z`, never by hand. The release archives themselves are made by `scripts/src/release.sh`.
