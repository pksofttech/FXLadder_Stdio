# Pico-PLC-FX1N/FX3N V1.08: protocol notes for a Rust module

These notes describe observed behaviour of **one Raspberry Pi Pico RP2040** running a modified `Pico-PLC-FX1N V1.08` firmware. They are a development reference, not a complete or official Mitsubishi FX specification. Other FX devices, firmware builds and communication modules can behave differently. Preserve existing programs and test against a disconnected test board.

## Scope and terminology

- Host: Linux PC running the Rust application. Device: Pico PLC over USB CDC serial.
- **Download / write to PLC**: host sends encoded Ladder program bytes to Pico.
- **Upload / read from PLC**: host reads encoded program bytes from Pico.
- **Monitor**: host periodically reads current X, Y, M, etc. The Pico executes the existing program; a monitor does not simulate PLC execution.
- **Simulation** without hardware is a separate Ladder interpreter; this document does not specify one.
- Firmware identification: [firmware.uf2](firmware.uf2), SHA-256 `9ef6af98f2c67d4fe4cfbc64f05eef2b79e3bf7ca3a8baab3393006097f434a2` is the file flashed during the tests. The user confirmed X0–X3 → Y0–Y3, T0 and C0 worked physically. RUN LED GPIO2 and ERR LED GPIO3 were left unchanged.
- Existing PLC programs can be retained separately from firmware. Flashing the UF2 does not prove Ladder was backed up.

## Serial transport and framing

Tested Linux device: `/dev/ttyACM0`, with stable discovery under `/dev/serial/by-id/*PicoArduino*`; device paths can change after replug. Open at **38400 baud, 7 data bits, even parity, 1 stop bit (7E1)**. Use timeouts, serialize all requests on a single connection, and validate replies. Opening with DTR/RTS changes caused an intermittent `EPROTO` before a USB reconnect; do not assume all serial adapters support modem-control ioctls. USB CDC baud settings describe the requested line coding; actual implementation is firmware-dependent.

Before each tested request send `ENQ = 05` and wait for `ACK = 06`; timeout/NAK is a failure. ASCII-framed requests are:

```text
STX  ASCII_BODY  ETX  CHECKSUM_ASCII
02   ...         03   two uppercase hex ASCII characters
```

Checksum is `(sum(ASCII_BODY bytes) + 0x03) & 0xff`: includes ETX, excludes STX. Example:

```text
ENQ            05
ACK            06
Read D0 body   0100002
Request        02 30 31 30 30 30 30 32 03 35 36
Reply          02 30 30 30 30 03 43 33
               STX "0000" ETX "C3"
```

The tested read response is `STX + ASCII_HEX_DATA + ETX + ASCII_CHECKSUM`, with checksum calculated over response payload and ETX. Decode pairs of ASCII hex into bytes and validate the expected length. Write/control responses were a single `06` ACK; `15` is NAK in the community reference. ACK alone does **not** prove a state changed: read back and check the effect.

Use a bounded read-exact loop and preserve partial bytes; distinguish timeout, disconnect, NAK, malformed frame, wrong checksum and unexpected length. Do not print only success for ACK.

## Device reads observed

The following bodies were tested as ASCII strings. Addresses are **protocol byte addresses**, not Ladder device identifiers. `NN` is a byte count in two hex digits.

| Body | Intended read | Evidence and limitation |
|---|---|---|
| `00E0202` | Model identifier, two bytes | Response `6266` observed and described in FX1N community traces. |
| `0100002` | D0, two bytes | Response `0000` observed. Nonzero conversion and write are not validated. |
| `0008002` | X input bytes | Returned `0000` in idle samples. X0–X3 were physically verified through Ladder; individual protocol X bit mapping has not been independently cross-checked against known simultaneous inputs. |
| `000A001` | Y output byte, candidate mapping | Returned `00` even while the user confirmed `M8013 → Y0` output physically worked. **Do not use this mapping as verified Y monitor.** Investigate device address translation, byte/bit layout and firmware. |
| `001C101` | Candidate M8008–M8015 byte | Bit 4 (M8012) and bit 5 (M8013) toggled at approximately 50 ms and 500 ms half-periods respectively. Correlate on the target. |
| `E0001C001` | Firmware status | Observed `09` after RUN request; `00` observed before. `0A` is documented by a community trace as STOP but has not been independently verified on this firmware. Treat other values as `Unknown`, not STOP. |

X and Y device names in Mitsubishi FX are conventionally octal; physical input ordinal 8 may be called `X10`. The firmware README calls its last physical inputs `X8`, `X9`; do not assume the firmware's labels and FX address parsing are identical without measurement.

**D0 write caveat:** body `11000023412` was acknowledged, but a following `0100002` returned `0000`. This did not establish a valid D0 write. Do not expose register writes as working until address mapping, byte order, mode and a nonzero read-back are demonstrated.

## Reading a Ladder program from Pico

On this board `E01` reads program bytes. The **observed program start address is `0x805C`** and a 32-byte read body is `E01805C20`. A response is ASCII hexadecimal representing the program bytes in storage order. Read in bounded chunks, validating each frame; reading 4,000 bytes as 125 chunks of 32 worked. Do not assume the program starts here or has that capacity on another model. Store raw data along with model, length, time, checksum and firmware identity.

Example observed original Ladder:

```text
Body:       E01805C06
Data:       00 24 00 C5 0F 00
Meaning:    LD X0; OUT Y0; END
```

An acknowledged read does not recover editor comments, labels or original project metadata.

## Writing Ladder and setting RUN

The following sequence was used on the test board. **Writing while RUN can change outputs.** This firmware accepted writes while its reported state was RUN; do not assume this is supported on actual Mitsubishi hardware. Start from a verified backup and protect the physical process. The firmware `B`/`E8` steps were taken from community traces; precise meanings and persistence guarantees for this firmware have not been fully verified.

1. Read and save the original program. Validate the new program and its memory bounds.
2. Send `E11` + four ASCII hex address digits + two ASCII hex byte-count digits + program bytes encoded as uppercase ASCII hex. For example, the tested body for `LD X0; OUT Y0; END` is `E11805C06002400C50F00`. Wait for `ACK`.
3. Send body `E8760E`, wait for `ACK`, then body `B`, wait for `ACK`.
4. Read back with `E01` and compare **every written byte**, including checksum and response length. ACK is not sufficient.
5. If RUN is desired, send body `E7240E`, wait for `ACK`, and read `E0001C001`. The Pico returned `09` and the user then confirmed output operation. This command was inferred from the related author's library; the exact compatibility with other FX implementations is unverified.
6. Monitor inputs/outputs and observe actual hardware. A matching program image and RUN status do not prove physical I/O is correct.

Tested single-frame program writes were at most 32 bytes; larger writes require chunk limits, addressing, transaction recovery and persistence testing. There is no verified atomic program-write, remote STOP, retry/idempotence or crash-recovery procedure. Do not blindly resend writes after timeout. A full program includes `END`; bytes after it can retain earlier data.

## Small instruction encoding subset

All byte sequences below are little-endian 16-bit instruction words. These were written/read back on the Pico; execution confirmation is noted separately. Do not generalize to all FX instruction families.

| Instruction | Bytes | Evidence |
|---|---|---|
| `LD X0` | `00 24` | Physical X0 → Y0 test passed. |
| `LD X1` / `X2` / `X3` | `01 24` / `02 24` / `03 24` | User confirmed four direct I/O paths. |
| `OUT Y0` / `Y1` / `Y2` / `Y3` | `00 C5` / `01 C5` / `02 C5` / `03 C5` | User confirmed direct I/O paths. |
| `LD T0` | `00 26` | User confirmed timer example. |
| `OUT T0 K10` | `00 06 0A 80 00 80` | T0 ≈ 1 s physically confirmed. |
| `LD C0` | `00 2E` | User confirmed counter example. |
| `OUT C0 K3` | `00 0E 03 80 00 80` | User confirmed count to three. |
| `RST C0` | `0C 00 00 8E` | User confirmed reset via X1. |
| `LD M8013` | `0D 2F` | User confirmed physical `M8013 → Y0` operation; protocol Y read was inconsistent. |
| `END` | `0F 00` | Used in confirmed examples. |
| `AND X1` | `01 44` | Data was written and read back, but execution of this specific AND was not independently verified. |

Examples (spaces separate bytes):

```text
LD X0; OUT T0 K10; LD T0; OUT Y0; END
00 24 00 06 0A 80 00 80 00 26 00 C5 0F 00

LD X0; OUT C0 K3; LD C0; OUT Y0; LD X1; RST C0; END
00 24 00 0E 03 80 00 80 00 2E 00 C5 01 24 0C 00 00 8E 0F 00

LD M8013; OUT Y0; END
0D 2F 00 C5 0F 00
```

M8011, M8012, M8013, M8014 are nominally 10 ms, 100 ms, 1 s and 60 s clocks. Five seconds of USB sampling observed M8012 and M8013 toggling at expected approximate rates; M8011 cannot be accurately verified at the sampling rate used and M8014 requires a much longer measurement. Sample timing can alias short pulses. Verify the target scan time and use an oscilloscope or logic analyzer for precise timing.

## Hardware profile of modified firmware

| Address | GPIO | Behaviour |
|---|---:|---|
| X0, X1, X2, X3 | 10, 11, 12, 13 | Active Low; internal pull-up. User confirmed X0–X3 in direct Ladder tests. |
| Y0, Y1, Y2, Y3 | 15, 14, 7, 6 | Direct outputs; user confirmed four direct paths. |
| TX1, RX1 | 8, 9 | Firmware was redirected to RP2040 UART1; actual serial transfer has **not** been physically verified. |
| RUN_LED, ERR_LED | 2, 3 | Original firmware behaviour retained. |

X4–X9 and Y4–Y6 physical GPIO scanning/driving were limited in the patched firmware. Do not assume their Ladder bits have meaningful hardware I/O. Pico GPIO is 3.3 V, not 24 V tolerant.

## Suggested Rust API and validation

Separate transport, frame codec, device operations, compiler and UI. A suitable outline:

```rust
trait Transport { fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, Error>; }
struct FxClient<T> { transport: T }
// handshake(); read_bytes(address, len); read_program(offset, len);
// write_program_checked(bytes); request_run(); read_status();
// poll_inputs(); poll_outputs_unverified();
```

The example is an interface sketch, not a complete compilable Rust implementation. Pin the serial-port crate and version chosen by the project; validate support for Linux 7E1, USB CDC DTR/RTS and reconnect behaviour. Protect serial ownership with a mutex or one worker; polling and writes must not interleave bytes. Reconnect and re-read model/status; never auto-resend a program write after reconnect. Use explicit address and count limits and checked integer arithmetic; check readback before reporting success.

Tests should cover checksum examples above, partial frame assembly, NAK/timeouts, invalid ASCII, incorrect checksums/length, control ACK versus framed data, 0x805C offset arithmetic, byte order and the exact instruction examples. Hardware-in-the-loop tests should verify RUN, status transitions, X low/high, GPIO outputs, timer and counter; a physical measurement should resolve the Y monitor discrepancy. Add actual compiler support only for instructions with verified encoding and semantics. Do not mark M8011/M8014 timing, UART1 or Y monitoring verified based on these notes.

## References

- Firmware project: https://github.com/suratin27/Pico-PLC-FX1N
- Related precompiled PicoPLC library (describes FX2N; not proven identical): https://github.com/suratin27/PicoPLC
- Community FX programming protocol traces and instruction encoding, not an official specification: https://github.com/bomingfeng/Fx2N/blob/master/doc/21.txt
- Official FX instruction semantics: https://dl.mitsubishielectric.com/dl/fa/document/manual/plc_fx/jy992d88101/jy992d88101e.pdf
- RP2040 pin functions: https://www.raspberrypi.com/documentation/pico-sdk/hardware.html
