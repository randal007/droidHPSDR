# cw-v1-s-v7

## Name

`cw-v1-s-v7` (small model, version 7).

## What it is

A neural decoder for Morse code (CW) audio. The network takes spectral features of the
received audio and produces, frame by frame, scores for a set of 49 output symbols
(characters and control tokens). The application turns those scores into text.

The model is a small network with about 0.57 million parameters: a convolutional front end
followed by a two-layer recurrent (GRU) part. It is stored in ONNX format and run by the
application's inference engine (tract), so no separate machine-learning framework is needed
to use it.

## Files

| File | Purpose |
|---|---|
| `model.onnx` | Full model (offline decoding). |
| `model-stream.onnx` | Streaming variant used for live decoding. |
| `model.json` | Model metadata: feature set, vocabulary size, network sizes, format version. |
| `parity_feats.f32`, `parity_key.f32`, `parity_logits.f32` | Reference data for the parity self-test (`cw-cli selftest`), which compares the runtime output with the reference output. |

## Model file

- `model.onnx`: 2 285 144 bytes
- SHA-256: `9c4e62f12a460efc011bb547bcf648ce0df8dc8228e9d084c2bc079b5ecf22bb`

## License

Apache License 2.0 (see `LICENSE` in the archive that contains this model).

## Intended use

Decoding Morse code from recorded or live receiver audio, for amateur radio operators
and hobbyists, inside the decoder application. The text it produces is a suggestion to be read
and checked by the operator.

## Known limitations

- Accuracy depends on the signal: it falls with weak signals, strong interference, overlapping
  stations, and unusual or irregular sending.
- Callsigns, exchanges and abbreviations that differ from those the model has seen may be
  decoded wrongly. The optional language-model context files improve some cases but do not
  remove errors.
- The reported error rates are measured on specific test sets. They are not a guarantee for
  any other recording, receiver or band condition.
- The model is not designed for any use where a wrong decoding could cause harm.
