# Deployment

Build frontend assets first if you use Vite. Set APP_URL to the production origin, then run `laravel site:build`. Deploy only the output directory's contents to a host supporting directory indexes. No application runtime is needed.

Use `site:check` and `site:list` to inspect the publishing plan and `site:serve` to preview generated files. For draft previews use both `site:build --drafts` and `site:serve --drafts`. Use normal Laravel server mode to develop handlers. Do not select pages that require authentication or write to application state. Arbitrary HTML links in your own templates are not rewritten.

The package will not publish redirects, JSON endpoints or non-200 responses. Errors fail the build and preserve prior output. A build manifest marks package-managed output. Do not add hand-maintained files directly to that generated directory.
