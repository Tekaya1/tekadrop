# TekaDrop website

Plain files, no build step. `config.js` holds what you fill in: donation link, email, another app.

## Put it online (free)

1. Write your email in `config.js`. The donation link can come later.
2. On GitHub: New repository, name `tekadrop-site`, then "uploading an existing file". Drag in everything from this folder, not the folder itself.
3. On Render: New, Static Site, choose the repository. Leave the build command empty and write `.` as publish directory.
4. Open the address that Render shows. Try both downloads.

A change on GitHub updates the site by itself.

## New version of the app

Do not only swap the files in `downloads`: size, version and fingerprint on the pages must match. They are written by `site/build.py` in the source of TekaDrop.
