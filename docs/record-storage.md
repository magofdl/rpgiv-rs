# Record images and migration checks

The old layout expanded each packed digit to a text position. A synthetic layout with 90 character positions and two 6P 0 fields took 102 positions. It now takes 98 bytes. An image copy to CHAR(98) preserves both fields, including the last sign nibble. Run `cargo test --locked --test packed` to reproduce this case.

| Feature | Local behavior | Boundary |
|---|---|---|
| DDS P, PACKED | 1–63 digits, implied scale, signed BCD, even precision padding | Numeric stores normalize the sign. Raw byte copies preserve bytes. |
| DDS S, ZONED | One position per digit, ASCII overpunch | Native EBCDIC zones and CCSID conversion require host validation. |
| External and positional structures | Offsets count bytes. Writes validate overlapping views before committing. | No implicit alignment or native date encoding. Invalid packed bytes fail immediately. |
| Qualified structures | Declaration order, %SIZE, %SUBST, LIKEDS, explicit EXTNAME | Whole-image transfers require matching widths. Use a qualified or positional layout for a named buffer. |
| Shared logical fields | Matching DDS definitions share values and independent cursors. | Optional read_views links identical layouts, keys and initial rows. Alternate sort orders and physical locking are outside this model. |
| Character images | MOVE, MOVEL, padding, comparison and typed subfile storage | Ordinary string operations and scripted host responses are not general binary transports. |
| Concurrency checks | Inject a field change or deletion at EXFMT and check the reread, rejection, writes and refreshed view. | F03 alone does not exercise confirmation, concurrent updates or transaction isolation. |

For generated maintenance programs, first verify the DDS and key order. Then test READC with a changed row, reread the same key through the update file, and distinguish an unchanged record from a competing edit. Check the expected update or rejection against an independent oracle. Compare bytes on IBM i before relying on a production layout.

References include [IBM packed decimal](https://www.ibm.com/docs/it/ssw_ibm_i_76/pdf/sc092508.pdf#page=326), [zoned decimal](https://www.ibm.com/docs/en/i/7.6.0?topic=type-zoned-decimal-format) and [MOVEL](https://www.ibm.com/docs/en/i/7.5.0?topic=codes-movel-move-left).
