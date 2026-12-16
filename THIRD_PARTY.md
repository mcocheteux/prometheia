# Third-party components

Prometheia’s own code uses the [GNU Affero General Public License, version 3](LICENSE). Dependencies and bundled third-party assets retain their upstream licenses. The versions used for a build are recorded in the npm and Cargo lockfiles and in the rclone packaging script.

- DM Sans and DM Serif Text are distributed under the SIL Open Font License 1.1. The desktop bundles include the [DM Sans notice](extension/fonts/OFL-DM-Sans.txt) and [DM Serif Text notice](assets/OFL-DM-Serif-Text.txt). The Chromium connector also includes the DM Sans notice.
- The PDF reader uses [PDF.js](https://github.com/mozilla/pdf.js), which is licensed under Apache-2.0.
- Formatted citations use [Citation.js](https://github.com/citation-js/citation-js) and [citeproc-js](https://github.com/Juris-M/citeproc-js). The locked citeproc-js 2.5.0 package offers CPAL 1.0 or AGPLv3-or-later in its bundled license file. See the upstream [license notice and source](https://registry.npmjs.org/citeproc/-/citeproc-2.5.0.tgz). Citation Style Language styles and locales retain their own attribution and license notices.
- Desktop packages build [rclone 1.76.1](https://github.com/rclone/rclone/tree/v1.76.1) for cloud sync using Go 1.27.5. The included [Go dependency patch](tooling/rclone-go-security.patch) upgrades the external IDNA dependency to the fixed version. The bundled rclone notice contains its upstream MIT license and copyright.
