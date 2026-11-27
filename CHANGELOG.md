# Changelog

All notable changes to Gloomy are listed here, newest first. Gloomy is in early development and has no releases yet, so everything is under "Unreleased". Entries marked **Breaking** need changes in programs that use Gloomy.

## Unreleased

### Fixed

- Email fields with the `Email` validation rule now accept valid addresses. Before, the rule's pattern was itself invalid, so every email address was reported as an error.
