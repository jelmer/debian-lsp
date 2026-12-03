# GitLab CI integration

A reusable CI job template that runs `debian-lsp check` on a Debian
source tree and posts the resulting diagnostics as merge-request
discussions via [reviewdog](https://github.com/reviewdog/reviewdog).

## Usage

Add this to the downstream project's `.gitlab-ci.yml`, pinning to a
release tag rather than a branch so updates land deliberately:

```yaml
include:
  - project: 'jelmer/debian-lsp'
    ref: v0.1.12
    file: '/.gitlab/ci/debian-lsp-review.yml'

debian-lsp-review:
  extends: .debian-lsp-review
  variables:
    DEBIAN_LSP_PATHS: debian
```

When `REVIEWDOG_REPORTER` is `gitlab-mr-discussion` or
`gitlab-mr-commit`, the job needs a CI/CD variable
`REVIEWDOG_GITLAB_API_TOKEN` with `api` scope (project or group
token). reviewdog uses it to post discussions on the MR. The `local`
reporter prints to the job log and does not need a token.

## Configurable variables

Three variables control how reviewdog surfaces findings:

- `REVIEWDOG_REPORTER` picks where the output goes.
  `gitlab-mr-discussion` posts each finding as its own MR discussion
  thread; `gitlab-mr-commit` posts them as commit comments on the MR
  head; `local` prints to the job log and skips the API entirely
  (useful for debugging without a token).
- `REVIEWDOG_FILTER_MODE` decides which findings are reported.
  `added` keeps only findings on lines the MR adds or changes;
  `diff_context` also includes lines shown as context in the diff;
  `file` includes any finding in a file the MR touches; `nofilter`
  reports everything debian-lsp emits.
- `REVIEWDOG_FAIL_LEVEL` decides when reviewdog itself exits
  non-zero, which fails the CI job. `none` never fails; otherwise
  it fails when any finding at or above the given severity
  (`info`, `warning`, `error`) made it past the filter.

| Variable                | Default                | Notes                                                                                        |
| ----------------------- | ---------------------- | -------------------------------------------------------------------------------------------- |
| `DEBIAN_LSP_VERSION`    | pinned release         | Release tag to download (without the leading `v`). Set to `latest` to resolve at job time.   |
| `DEBIAN_LSP_PATHS`      | `debian`               | Space-separated files or directories to check.                                               |
| `REVIEWDOG_VERSION`     | (empty)                | reviewdog release tag (e.g. `v0.20.3`); empty lets `install.sh` pick the latest.             |
| `REVIEWDOG_REPORTER`    | `gitlab-mr-discussion` | One of `gitlab-mr-discussion`, `gitlab-mr-commit`, `local`.                                  |
| `REVIEWDOG_LEVEL`       | `warning`              | reviewdog reporting level.                                                                   |
| `REVIEWDOG_FILTER_MODE` | `added`                | One of `added`, `diff_context`, `file`, `nofilter`.                                          |
| `REVIEWDOG_FAIL_LEVEL`  | `none`                 | One of `none`, `info`, `warning`, `error`.                                                   |
