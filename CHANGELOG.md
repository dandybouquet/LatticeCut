# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Linux AppImage (x86-64).

### Fixed

- Print view: printing pictures on Linux did nothing, or left them blank.

## [0.4.0] - 2026-12-23

First public release.

### Added

- Canvas view: import SVGs, Inkscape files and images, and choose whether each
  piece is cut, scored, drawn or printed.
- Layout view: place pieces on one or more mats, with custom sizes, cut settings
  and auto-packing.
- Print view: print layouts, with customizable double-sided printing.
- Cut view: cut mats with a machine through its driver plugin, or try it with
  the built-in simulator.
