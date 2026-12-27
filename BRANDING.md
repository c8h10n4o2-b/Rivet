# <img src="docs/images/rivet.png" width="40" height="40" align="left" alt=""> Rivet branding policy

The Rivet name, hexagonal rivet icon and “Project Rivet” identify this project and its official builds. This policy explains how to use those identifiers without misleading users about who made, signed or supports a build.

The [Mozilla Public License 2.0](LICENSE) governs the source. Section 2.3 addresses trademarks and logos. This policy adds no restrictions to the software licence, limits no rights under applicable law and makes no claim of trademark registration.

## Describing or sharing Rivet

- Use the name in reviews, tutorials, documentation, comparisons and accurate compatibility statements. You may show the icon and unaltered screenshots to identify Rivet in that context.
- You may mirror an unchanged official build with its branding intact. Identify the original release and link to its source. Retain the notices and make clear who runs the mirror.
- Local builds for private work, testing or a contribution to Rivet can retain the original branding.

## Distributing a fork

Give a separately distributed modified build its own product name and icon. Identify the maintainer in the executable properties, documentation, support links and download page. A description such as “Harbour, an independent fork of Rivet” gives credit without implying endorsement. Keep the original copyright and licence notices.

Use your own signing identity, trust records and update feed for a fork, or disable its updater. Otherwise, users of the fork could be offered a Project Rivet executable that replaces their custom build. Review the product resources in `build.rs`, the source URL in `Cargo.toml` and the update settings in `src/updates.rs` and `src/trust.rs`.

## Official releases

Project Rivet publishes official builds through [its GitHub Releases page](https://github.com/c8h10n4o2-b/Rivet/releases). An official build is an unmodified executable issued by the project and signed by its authorised release key. Compiling the same source, using the icon or hosting a mirror does not confer official status or project support.

For permission to use the branding in a way that suggests partnership or endorsement, contact the maintainers through a [repository issue](https://github.com/c8h10n4o2-b/Rivet/issues) before doing so.
