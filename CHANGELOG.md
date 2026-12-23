# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Linux AppImage (x86-64).
- Print view: Export to PDF saves every mat's front and back at real size, to
  print later.
- Cut settings: a print margin (0.25 in by default), separate from the cut
  margin. Nothing is printed that close to the paper's edge, so a printer's own
  margins don't get in the way; pieces can still be placed there.

### Fixed

- Print view: printing pictures on Linux did nothing, or left them blank.
- Print view: pages printed on Linux were moved in by the printer's margins and
  shrunk to fit, so print then cut didn't line up. They now print at real size.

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
