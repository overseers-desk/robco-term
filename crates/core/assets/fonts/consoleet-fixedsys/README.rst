
Remakes of the "Fixedsys" font.


Package contents
================

* consoleet_fx.otf: OTF reexport of kika's Fixedsys Excelsior
  (resembles the Fixedsys from Windows 2.x — referred to below as FX2)
* consoleet_fxv.otf (Fixedsys Smooth):
  A smooth-edge variant of Fixedsys Excelsior.
* consoleet_fx1s.otf (Fixedsys 1S):
  This font resembles the Windows 1.x font "System". It still looks largely
  like Fixedsys, but has a few subtle differences. (See below for details.)
* consoleet_fx1sv.otf (Fixedsys 1S Smooth):
  Smooth-edge variant of 1S.
* consoleet_fx1t.otf (Fixedsys 1T):
  This font resembles the Windows 1.x font "Terminal". It still looks largely
  like Fixedsys, but has a few subtle differences. (See below for details.)
* consoleet_fx1tv.otf (Fixedsys 1T Smooth):
  Smooth-edge variant of 1T.


Fixedsys
========

Due to issues with FreeType rendering TTFs with uneven antialiasing,
Consoleet provides an OTF version of the same font without alterations
to the glyphs, but filed as "Consoleet Fixedsys".


The font was originally authored by Darien Valentine
[@bathos](https://github.com/bathos) and provided via a now-defunct site at
[fixedsysexcelsior.com](http://www.fixedsysexcelsior.com).

Kirill Pertsev [@kika](https://github.com/kika) is the current maintainer (as
of 2021-09-25), and the source code repository and issue tracker can be found
at [github.com/kika/fixedsys](https://github.com/kika/fixedsys/).

The creator(s) of this content have released it to the public domain. For
jurisdictions where this is not permitted, it is released under the terms of
the Creative Commons Zero Dedication.


Variations explained
====================

General
-------

* FX2: cell size is 8x16, cap height is 9px
* FX1: cell size is 8x12, cap height is 10px
  (= font is 11% taller/visually thinner; line spacing is also tighter)

Exclamation (U+0021)
--------------------

* FX2: the exclamation mark is bulbous
* FX1: it's pointy

Pound sign (U+0023)
-------------------

* FX2: standard stroke width (2px)
* FX1: thin stroke width (1px)

Dollar sign (U+0024)
--------------------

* FX1: vertically compressed due to smaller cell

Percent sign (U+0025)
---------------------

* FX2: The rings of the percent sign have consistent thickness
* FX1: The rings of the percent sign thin out to the right

Ampersand (U+0026)
------------------

* FX2: Head and body are connected by just one link not two

Apostrophe (U+0027)
-------------------

* FX2, FX1S: straight apostrophe
* FX1T: typographic apostrophe / looks like a quote

Slash (U+002F)
--------------

* FX2: does not share baseline
* FX1: shares a baseline with digits and letters

Zero (U+0030)
-------------

* FX2: glyph is 6px wide, the slash zone is 3x7;
  the second pixel column of the slash zone is
  blank, so it looks like there is an 'S'-shaped hole
* FX1S: glyph 6px, slash zone 2x8
* FX1T: glyph 7px, slash zone 3x8

Two (U+0032)
------------

* FX2: 3px high head
* FX1: 4px high head

Five (U+0035)
-------------

* FX1S: geometric bowl
* FX2, FX1T: bowl somewhat elliptic

Six (U+0036)
------------

* FX2, FX1T: The tip of the six glyph is wider (3px) than the neck (2px)
* FX1S: Tip is 2px, neck is 2px; it is not rotationally symmetric to the '9'
  glyph (tip is always 3px)

Grave accent (U+0060)
---------------------

* FX2, FX1S: looks like a diacritic
* FX1T: looks like a quote

Y (U+0079)
----------

* FX1: due to the smaller cell size, the y's foot is flattened

Latin1 (U+00A1-U+00FE)
----------------------

* FX2: complete
* FX1S: good population
* FX1T: sparsely populated
