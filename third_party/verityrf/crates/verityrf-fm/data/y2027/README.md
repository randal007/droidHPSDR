# 2027 FM table data

The per-record tables that VARA FM uses from 1 January 2027 (`TableSet::Y2027`; read by
`tables::parse_records` in `src/tables.rs`). They are random numbers with no generator behind
them, so they are shipped as data. Each file is a raw deflate stream (no zlib header), stored as
base64 text (`*.deflate.b64`) so the source holds no binary files; decoded and inflated once, at
first use (`vara_dsp::table_set::unpack_text`).

| file | inflated bytes | contents |
|---|---|---|
| `records_narrow.deflate.b64` | 1 984 786 | the 17 records of FM narrow |
| `records_wide.deflate.b64` | 3 302 010 | the 17 records of FM wide |

Records are stored 16 down to 0 (0 connect request, 1-13 data levels, 14 short, 15 start,
16 broadcast; layouts in `src/level.rs`). Each record: the channel interleaver (n values), the
turbo interleaver (k values), the marker positions (nc x markers values) and the marker rows
(nc x (spf - 1) values 0/1). Values are big-endian, 2 bytes each, or 3 bytes when the count is
over 65 000. A 2-byte check word (CRC-16/GENIBUS of all but the last three bytes) ends each file.
