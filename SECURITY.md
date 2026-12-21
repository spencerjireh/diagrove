# Security policy

## Reporting a vulnerability

Please report security problems privately through GitHub's private vulnerability
reporting: open the repository's **Security** tab and choose **Report a
vulnerability**. Do not open a public issue, pull request or discussion for a
security problem.

A useful report says what is affected (component, route or file), how to reproduce
it, and what an attacker could do with it. You will get an acknowledgement as soon as
the report has been read, and the fix and its disclosure are coordinated with you in
the advisory.

## Scope

In scope: the code in this repository, including the server (`crates/server`,
`crates/store`), the editor and viewer, the `.drawio` parser, the Docker images and
the Compose stack as shipped.

Out of scope: deployments run by other people, vulnerabilities in third-party
dependencies that are already publicly known (report those upstream; we track
advisories with `cargo deny`), and findings from automated scanners without a
demonstrated impact.

Please do not test against instances you do not run yourself, and never access or
change other people's data.

## Supported versions

Diagrove is pre-1.0. Security fixes are made on `main` and released in the next
version; older versions are not patched.
