# GitLab CI integration

A reusable CI job template that runs `debian-lsp check` on a Debian
source tree and posts the resulting diagnostics as merge-request
discussions via [reviewdog](https://github.com/reviewdog/reviewdog).

## Usage

Add this to the downstream project's `.gitlab-ci.yml`:

```yaml
include:
  - project: 'jelmer/debian-lsp'
    ref: main
    file: '/.gitlab/ci/debian-lsp-review.yml'

debian-lsp-review:
  extends: .debian-lsp-review
  variables:
    DEBIAN_LSP_PATHS: debian
```

The job needs a CI/CD variable `REVIEWDOG_GITLAB_API_TOKEN` with `api`
scope (project or group token). reviewdog uses it to post discussions
on the MR.

## Configurable variables

| Variable                | Default                | Notes                                                                           |
| ----------------------- | ---------------------- | ------------------------------------------------------------------------------- |
| `DEBIAN_LSP_VERSION`    | `latest`               | Release tag to download (without the leading `v`).                              |
| `DEBIAN_LSP_PATHS`      | `debian`               | Space-separated files or directories to check.                                  |
| `REVIEWDOG_VERSION`     | `latest`               | reviewdog release installed by `install.sh`.                                    |
| `REVIEWDOG_REPORTER`    | `gitlab-mr-discussion` | One of `gitlab-mr-discussion`, `gitlab-mr-commit`, `local`.                     |
| `REVIEWDOG_LEVEL`       | `warning`              | reviewdog reporting level.                                                      |
| `REVIEWDOG_FILTER_MODE` | `added`                | One of `added`, `diff_context`, `file`, `nofilter`.                             |
| `REVIEWDOG_FAIL_LEVEL`  | `none`                 | `none` means the job never fails on findings.                                   |

## How it works

1. Runs on `merge_request_event` pipelines by default.
2. Downloads the matching `debian-lsp` binary from the latest (or pinned)
   GitHub release. Linux `x86_64` and `aarch64` are supported.
3. Installs reviewdog via its upstream `install.sh`.
4. Runs `debian-lsp check --rdjsonl $DEBIAN_LSP_PATHS` and pipes the
   output into `reviewdog -f=rdjsonl`.
