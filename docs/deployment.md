# Deployment

Build frontend assets first if you use Vite. Set APP_URL to the production origin, then run `laravel site:build`. Deploy only the output directory's contents to a host supporting directory indexes. No application runtime is needed.

`site:check` renders every page in a temporary directory and reports errors and broken links without a change to the output. `site:list` lists the pages of a build. `site:serve` previews the generated files. For draft previews use both `site:build --drafts` and `site:serve --drafts`. Use normal Laravel server mode to develop handlers. Do not select pages that require authentication or write to application state. Links to the site in HTML attributes are rewritten for the deployment prefix and the trailing slash. URLs in CSS and JavaScript are not rewritten.

A route that redirects is published as a redirect page. A path without a file extension must return HTML with status 200. Errors fail the build and preserve prior output. A build manifest, `.laravel-static-manifest.json`, marks package-managed output. Configure the host to hide it. Do not add hand-maintained files directly to that generated directory.
