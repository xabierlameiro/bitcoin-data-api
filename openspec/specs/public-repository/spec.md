# Public repository

## Purpose

What this repository may and may not hold.

## Requirements

### Requirement: Nothing private is published

The repository SHALL contain no credential, account id, personal email or
machine path, in any commit.

#### Scenario: Before going public

- **WHEN** the repository is about to change visibility
- **THEN** a secret scan over the full history SHALL report no finding
- **AND** every commit SHALL use a GitHub noreply address

#### Scenario: A secret in a pull request

- **WHEN** a commit adds something that looks like a credential
- **THEN** CI SHALL fail before merge

### Requirement: Commits describe the change and nothing else

Commits, branches and pull requests SHALL NOT carry co-author or attribution lines.

#### Scenario: An attribution line

- **WHEN** a commit message carries a co-author line
- **THEN** the commit check SHALL reject it

### Requirement: It runs without the owner's accounts

A newcomer SHALL be able to build, test and serve the API from a clean clone
with no AWS account and no API key.

#### Scenario: First run

- **WHEN** someone follows the README's local steps
- **THEN** the API SHALL serve a snapshot built from committed fixtures

### Requirement: Each user runs their own copy

The repository SHALL document how to deploy a copy with the user's own AWS
account and upstream keys. It SHALL NOT offer access to the owner's API.

#### Scenario: Someone wants the data as a feed

- **WHEN** a reader looks for an API key or a hosted endpoint
- **THEN** the README SHALL send them to the deployment steps
- **AND** it SHALL say that the sources' terms do not allow sharing the feed

### Requirement: Every source is credited

Each source SHALL be listed with its use and link in the README, and with its link
in the API's `sources` field, together with its licence when it has one.

#### Scenario: A new source

- **WHEN** a collector for an unlisted source is added
- **THEN** a test SHALL fail until the source is listed

#### Scenario: Terms that forbid the use

- **WHEN** a source's terms do not allow showing its data on the site
- **THEN** the source SHALL be replaced or removed before launch

### Requirement: Deploys use short-lived credentials

Deployment SHALL assume an AWS role through GitHub OIDC, limited to this
project's resources.

#### Scenario: A pull request from a fork

- **WHEN** CI runs for a fork
- **THEN** it SHALL have no access to AWS or to secrets
