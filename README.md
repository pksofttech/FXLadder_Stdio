<div align="center">
  <img src="assets/logo_full_card.png" alt="FXLadder Studio by pksofttech.org" width="680" />
  <h1>FXLadder Studio — Mitsubishi FX3U / FX3U Clone Ladder Diagram IDE, Simulator &amp; Modbus TCP Bridge</h1>
  <p>
    ซอฟต์แวร์ออกแบบ คอมไพล์ และจำลองวงจร PLC Ladder Diagram สำหรับ Mitsubishi FX3U / FX3U Clone และ Pico-PLC-FX1N พร้อมเชื่อมต่อ PKS Factory Simulator, Factory I/O, SCADA และ HMI ผ่าน Modbus TCP
  </p>
  <p>
    <em>Fast, modern Mitsubishi FX3U / FX3U Clone &amp; FX1N Ladder Logic &amp; Instruction List (.il) IDE, Pure-Rust Compiler/Decompiler, Real-Time Simulator with Timing Chart Oscilloscope, Dynamic FX Serial Online Monitor, and Dual-Role Modbus TCP Bridge written in Rust.</em>
  </p>
  <p>
    <a href="https://pksofttech.github.io/FXLadder_Stdio/">
      <img src="https://img.shields.io/badge/Website-FXLadder%20Studio-0ea5e9?style=for-the-badge&logo=googlechrome&logoColor=white" alt="Website" />
    </a>
    <a href="https://github.com/pksofttech/FXLadder_Stdio/releases">
      <img src="https://img.shields.io/badge/Release-v0.3.0-22c55e?style=for-the-badge&logo=github&logoColor=white" alt="Release v0.3.0" />
    </a>
    <img src="https://img.shields.io/badge/Rust%202021-egui%200.37-f97316?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 2021 / egui 0.37" />
    <img src="https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-6366f1?style=for-the-badge" alt="License: MIT OR Apache-2.0" />
  </p>
</div>

---

## 🚀 มีอะไรใหม่ใน v0.3 (What's New in Release v0.3)

- **Dual Target PLC Series (`FX3U` ↔ `FX1N`) & Hardware Auto-Detection**: สลับโปรไฟล์ **Mitsubishi FX3U** (`X0..X377`, `Y0..Y377`, `M0..M7679`, `S0..S4095`, `T0..T511`, `D8000..D8511`) และ **FX1N** (`X0..X177`, `Y0..Y177`, `M0..M1535`, `S0..S999`, `T0..T255`, `D8000..D8255`) พร้อมตรวจจับรุ่นบอร์ดอัตโนมัติจาก `D8000–D8003` (`FxPlcIdentity`) และสวิตช์สลับ Target ได้ทันทีจาก Status Bar
- **Auto Short PLC Tags สำหรับ `D8xxx` & `M8xxx` + Read-Only System Symbols**: แสดงชื่อ Tag สไตล์ PLC อัตโนมัติบน Ladder Canvas (`D8013:RTC_SEC`, `D8120:COM1_FMT`, `D8400:CH1_FMT`, `M8000` → `RUN_ON`, `M8013` → `CLK_1S` ฯลฯ) และใน SVG Export พร้อมล็อกช่อง `Symbol` เป็น **Read-Only** ใน Edit Dialog และ Properties Inspector สำหรับ Special Registers และ `FxFunc` (คงช่อง `Remark` ให้แก้ไขบันทึกย่อได้ตามปกติ)
- **Programming Port (COM1) Baud Rate & Live `D8120` Decoder**: ปุ่มเลือก Baud Rate แบบ 1 คลิก (`9600` / `19200` / `38400` / `57600` / `115200` `7E1`) พร้อมปุ่ม **Apply & Reconnect** ในทั้ง PLC Connection Setup และ PLC Parameter Dialog, แสดงถอดรหัส `D8120` สด (เช่น `0x0C81` → `9600 bps · 8N1`) และ Auto-Detect สแกนทุก Baud Rate อัตโนมัติ
- **Special Registers Reference โฉมใหม่ & ตัวอย่าง RS-485/FX1N เพิ่มเติม**: เพิ่มหมวดกรอง `RTC`, `Serial`, `Motion` พร้อมค้นหาด้วยชื่อ Tag และเพิ่มไฟล์ตัวอย่างรวมเป็น **14 ไฟล์** (`14_fx1n_rs485_rs.il`, `15_fx1n_running_light_y0_y17.il`, และอัปเดต `09_fx3u_modbus_rs485.il` ใช้ `D8400` + `ADPRW`)

---

## ✨ ฟีเจอร์หลัก (Key Capabilities)

### 1. Ladder Diagram & Instruction List (`.il`) IDE
- **องค์ประกอบวงจรครบครัน**: รองรับ Contacts (`NO`, `NC`, Rising Edge `↑` / `LDP`·`ANDP`·`ORP`, Falling Edge `↓` / `LDF`·`ANDF`·`ORF`), Coils (`OUT`, `SET`, `RST`), Timers (`TON`), Counters (`CTU`), Parallel Branches (`ORB`, `ANB`, `MPS`, `MRD`, `MPP`), Multi-line Comments และ Global Symbol Table
- **Auto Short PLC Tags (`D8xxx`/`M8xxx`) & Read-Only System Symbol Protection**: แสดงชื่อ Tag อัตโนมัติสำหรับ Special Registers / Special Relays บน Ladder Canvas พร้อมล็อกช่อง `Symbol` เป็น Read-Only สำหรับ Special Registers และ `FxFunc` เพื่อป้องกันการแก้ทับชื่อระบบ (แก้ไข `Remark` ได้อิสระ)
- **Bidirectional Ladder ↔ IL**: แปลงไป-กลับระหว่างผังวงจร **Ladder Diagram** และ **Instruction List (`.il`)** ได้อย่างแม่นยำ
- **Cross-Reference (`XRef`) & Auto-Save / Crash Recovery**: ค้นหาตำแหน่งการใช้งานอุปกรณ์ทุกจุดในโปรเจกต์พร้อมแจ้งเตือน **Double-Coil** อัตโนมัติ และระบบบันทึกอัตโนมัติพร้อมกู้คืนโปรเจกต์เมื่อโปรแกรมปิดไม่ปกติ
- **4 Schematic Styles + Export `.svg` (พร้อม Operand Tags) + Theme**: รองรับ 4 รูปแบบสัญลักษณ์ (`IEC 61131-3`, `JIC / NEMA`, `European DIN / JIS`, `Push Button & Pilot Lamp`), ส่งออกผังวงจรเป็นไฟล์เวกเตอร์ **`.svg`** คมชัดพร้อมชื่อ Operand Tags และสลับธีม **Light / Dark** ได้ทันที

### 2. Pure Rust FX3U / FX3U Clone / FX1N Compiler & Decompiler
- **Dual-Series Device Map (FX3U & FX1N)**:
  - **FX3U**: `X0..X377` (256 Octal), `Y0..Y377` (256 Octal), `M0..M7679`, `M8000..M8255` (Special Relays), `S0..S4095` (State Relays), `T0..T511`, `C0..C255` (`C0..C199` 16-bit, `C200..C255` 32-bit), `D0..D7999`, `D8000..D8511` (`D8400–D8439` CH1/CH2 Modbus), `P0..P4095`
  - **FX1N**: `X0..X177` (128 Octal), `Y0..Y177` (128 Octal), `M0..M1535`, `M8000..M8255` (Special Relays), `S0..S999` (State Relays), `T0..T255`, `C0..C255` (`C0..C199` 16-bit, `C200..C255` 32-bit), `D0..D7999`, `D8000..D8255` (`D8120–D8130`), `P0..P127`
  - รองรับ `K1..K4` Digit-Specified Bit Devices ในทั้งสองรุ่น
- **Round-trip Machine Code**: คอมไพล์เป็น FX Machine Code (เริ่มที่แอดเดรส `0x805C`, สูงสุด 4,000 bytes) และดีคอมไพล์กลับจาก PLC เป็น Ladder Diagram ได้ครบถ้วน
- **รองรับ 75 Applied Instructions (`FNC`) ใน 9 หมวด**:

| หมวด (Category) | จำนวน | คำสั่งที่รองรับ (Instructions) |
| :--- | :---: | :--- |
| **Data Move & Block** | 10 | `MOV`, `DMOV`, `MOVP`, `BMOV`, `FMOV`, `XCH`, `ZRST`, `BCD`, `BIN`, `SWAP` |
| **Compare** | 9 | `CMP`, `DCMP`, `ZCP`, `=`, `>`, `<`, `<>`, `<=`, `>=` |
| **Arithmetic / Math** | 15 | `ADD`, `SUB`, `MUL`, `DIV`, `INC`, `DEC`, `INCP`, `DECP`, `DADD`, `DSUB`, `DMUL`, `DDIV`, `DINC`, `DDEC`, `NEG` |
| **Bitwise & Rotate** | 11 | `WAND`, `WOR`, `WXOR`, `ROL`, `ROR`, `ALT`, `ALTP`, `DECO`, `ENCO`, `PLS`, `PLF` |
| **FIFO & Bit Shift** | 4 | `SFWR`, `SFRD`, `SFTR`, `SFTL` |
| **Program Flow** | 10 | `CJ`, `CALL`, `SRET`, `FEND`, `FOR`, `NEXT`, `MC`, `MCR`, `STL`, `RET` |
| **Motion / PWM** | 6 | `PLSY`, `PWM`, `PLSR`, `ZRN`, `DRVI`, `DRVA` |
| **RTC / Clock** | 2 | `TRD`, `TWR` |
| **RS-485 / Modbus / Inverter** | 8 | `FROM`, `TO`, `RS`, `ADPRW`, `IVCK`, `IVDR`, `IVRD`, `IVWR` |

### 3. Real-Time Simulator & Hardware Online Monitor
- **Offline Simulator + Live Timing Chart (Oscilloscope)**: จำลองการทำงานของวงจรแบบเรียลไทม์พร้อมไฮไลต์กระแสไฟไหล (`Run / Stop`, `Single Step`) และ **Live Timing Chart / Signal Waveform Monitor** สำหรับดูกราฟคลื่นสัญญาณสด
- **FX Serial Dynamic Online Monitor & Live Control**: เชื่อมต่อ **Mitsubishi FX3U / FX3U Clone** และ **Pico-PLC-FX1N** ผ่านพอร์ต Serial USB-CDC / RS-232 (`9600–115200 bps, 7E1` ค่าเริ่มต้น `38400 7E1` + Multi-Baud Auto-Detect & **Apply & Reconnect**) รองรับ **Download (Write)**, **Upload (Read)**, **Dynamic Online Monitor Polling** (`D0..D7999`, `M0..M511`) และ **Live HW Force Bit & Write Register**
- **PLC Hardware Auto-Detection, Diagnostics & Utilities**: ตรวจจับรุ่นบอร์ดอัตโนมัติจาก `D8000–D8003` (`FxPlcIdentity`), แผงตรวจสอบสถานะและรหัส Error (`D8004`, `D8060–D8067`), **PLC Parameter Header Editor** (`0x8000..0x805B`) พร้อม **Live `D8120` CH1 Comm Decoder**, และ **PLC Real-Time Clock Sync** (`D8013..D8019`)

### 4. PKS Factory Simulator & Dual-Role Modbus TCP Bridge
- **Pure `std::net` Implementation**: พัฒนาด้วย Rust Standard Library ล้วน (Zero external dependencies) รองรับทั้ง **Modbus TCP Client** และ **Modbus TCP Server** (ค่าเริ่มต้น `127.0.0.1:1502`)
- **Custom Modbus TCP Register Mapping & Presets**: กำหนดการแมปรีจิสเตอร์และบันทึก Preset ได้อย่างอิสระสำหรับ **PKS Factory Simulator**, **Factory I/O**, **SCADA** และ **HMI** (ค่าเริ่มต้น: `X0..X27` DI, `Y0..Y17` DO, `D100..` AI, `D200..` AO)

### 5. Built-in Software Updater
- ระบบอัปเดตอัตโนมัติในตัวพร้อม **Safety Lock** (ป้องกันการอัปเดตระหว่าง Online Monitor, Simulation หรือเมื่อยังมีไฟล์ที่ไม่ได้บันทึก) รองรับทั้ง GitHub Releases และ Private JSON Server (`latest.json`)

---

## 🔌 ฮาร์ดแวร์ที่รองรับ & การแมปขา (Hardware & Pin Mapping)

### ตารางเปรียบเทียบโปรไฟล์ PLC: `FX3U / FX3U Clone` vs `FX1N / Pico-PLC-FX1N`
| รายการ (Specification) | Mitsubishi FX3U / FX3U Clone | Mitsubishi FX1N / Pico-PLC-FX1N |
| :--- | :--- | :--- |
| **Digital I/O (Octal)** | `X0..X377` (256 DI) / `Y0..Y377` (256 DO) | `X0..X177` (128 DI) / `Y0..Y177` (128 DO) |
| **Internal / Special Relays** | `M0..M7679`, `M8000..M8255`, `S0..S4095` | `M0..M1535`, `M8000..M8255`, `S0..S999` |
| **Timers / Counters** | `T0..T511` / `C0..C255` (16-bit & 32-bit) | `T0..T255` / `C0..C255` (16-bit & 32-bit) |
| **Data / Special Registers** | `D0..D7999`, `D8000..D8511` (`D8400–D8439` CH1/CH2), `P0..P4095` | `D0..D7999`, `D8000..D8255` (`D8120–D8130`), `P0..P127` |
| **Serial Protocol (COM1)** | FX Serial USB-CDC / RS-232 (`9600–115200 bps, 7E1`, Default `38400`) | FX Serial USB-CDC / RS-232 (`9600–115200 bps, 7E1`, Default `38400`) |
| **Program Memory** | Start Address `0x805C` | Start Address `0x805C` |
| **Parameter Header** | `0x8000..0x805B` (92 bytes) | `0x8000..0x805B` (92 bytes) |

### การแมปขาเริ่มต้นของ Pico-PLC-FX1N / Pico-FX3U (RP2040)
| Device | ประเภท (Type) | GPIO Pin | หมายเหตุ (Notes) |
| :--- | :--- | :---: | :--- |
| `X0` | Digital Input | `GP10` | Active Low, Internal Pull-up |
| `X1` | Digital Input | `GP11` | Active Low, Internal Pull-up |
| `X2` | Digital Input | `GP12` | Active Low, Internal Pull-up |
| `X3` | Digital Input | `GP13` | Active Low, Internal Pull-up |
| `Y0` | Digital Output | `GP15` | Active High |
| `Y1` | Digital Output | `GP14` | Active High |
| `Y2` | Digital Output | `GP7` | Active High |
| `Y3` | Digital Output | `GP6` | Active High |

### เอกสารอ้างอิงและเฟิร์มแวร์ (Docs & Firmware)
- [docs/PICO_FX1N_PROTOCOL_RUST.md](docs/PICO_FX1N_PROTOCOL_RUST.md) — รายละเอียดโปรโตคอลการสื่อสาร Pico-PLC-FX1N และการเขียนเชื่อมต่อด้วย Rust
- [docs/FX3U_Ladder_Rules_AI_v2.0.md](docs/FX3U_Ladder_Rules_AI_v2.0.md) — กฎและมาตรฐานการออกแบบ Ladder Diagram สำหรับ FX3U
- [docs/pico_fx1n_v108_tx0_rx1.uf2](docs/pico_fx1n_v108_tx0_rx1.uf2) — ไฟล์เฟิร์มแวร์พร้อมแฟลชสำหรับ Raspberry Pi Pico (FX1N v1.08, TX=GP0 / RX=GP1)

---

## 📂 ตัวอย่างวงจร (Included `.il` Examples)

รวมตัวอย่างโปรแกรม `.il` ทั้งหมด **14 ไฟล์** ในโฟลเดอร์ `example/` พร้อมเปิดใช้งานและจำลองได้ทันที:

| # | ไฟล์ตัวอย่าง (Example File) | คำอธิบาย (Description) |
| :-: | :--- | :--- |
| 01 | [example/01_motor_start_stop.il](example/01_motor_start_stop.il) | วงจรควบคุมสตาร์ท-สต็อปมอเตอร์แบบ Latching (Self-Holding) |
| 02 | [example/02_star_delta_timer.il](example/02_star_delta_timer.il) | วงจรสตาร์ทมอเตอร์แบบ Star-Delta พร้อมหน่วงเวลาด้วย Timer |
| 03 | [example/03_traffic_light.il](example/03_traffic_light.il) | วงจรควบคุมไฟจราจรอัตโนมัติแบบวนรอบ |
| 04 | [example/04_counter_batch_pack.il](example/04_counter_batch_pack.il) | วงจรนับจำนวนชิ้นงานและบรรจุหีบห่อด้วย Counter (`CTU`) |
| 05 | [example/05_auto_door_control.il](example/05_auto_door_control.il) | วงจรควบคุมประตูอัตโนมัติพร้อมเซ็นเซอร์และหน่วงเวลาปิด |
| 08 | [example/08_fx3u_demo_led_blink.il](example/08_fx3u_demo_led_blink.il) | ตัวอย่างไฟกระพริบสาธิตสำหรับบอร์ด FX3U / Pico-FX1N |
| 09 | [example/09_fx3u_modbus_rs485.il](example/09_fx3u_modbus_rs485.il) | ตัวอย่าง Modbus RTU Master ผ่าน RS-485 บน FX3U (`D8400`/`D8401`/`D8409` + `ADPRW`) |
| 10 | [example/10_auto_io_test.il](example/10_auto_io_test.il) | วงจรทดสอบอินพุต-เอาต์พุตอัตโนมัติ (Auto I/O Test) |
| 11 | [example/11_drum_rhythm_demo.il](example/11_drum_rhythm_demo.il) | ตัวอย่างจังหวะไฟวิ่ง/กลองแบบลำดับเวลา (Drum Rhythm Demo) |
| 12 | [example/12_pico_modbus_rtu_slave.il](example/12_pico_modbus_rtu_slave.il) | ตัวอย่างการตั้งค่า Pico-PLC-FX1N เป็น Modbus RTU Slave |
| 13 | [example/13_pico_modbus_rtu_master.il](example/13_pico_modbus_rtu_master.il) | ตัวอย่างการตั้งค่า Pico-PLC-FX1N เป็น Modbus RTU Master |
| 14 | [example/14_fx1n_rs485_rs.il](example/14_fx1n_rs485_rs.il) | ตัวอย่างการสื่อสาร RS-485 บน FX1N ด้วยคำสั่ง `RS` (`D8120`, `M8122`/`M8123`, `M8161`) |
| 15 | [example/15_fx1n_running_light_y0_y17.il](example/15_fx1n_running_light_y0_y17.il) | ตัวอย่างไฟวิ่ง 16 เอาต์พุต (`Y0..Y17`) พร้อมปุ่ม Pause และ Lamp Test บน FX1N |
| 17 | [example/17_factory_io_from_a_to_b.il](example/17_factory_io_from_a_to_b.il) | ตัวอย่างเชื่อมต่อ Factory I/O ฉาก From A to B ผ่าน Modbus TCP |

---

## 🏗️ โครงสร้างโปรเจกต์ (Workspace Architecture)

```text
FXLadder_Stdio/
├── apps/
│   └── desktop/      # Desktop application entrypoint (fxladder-studio), windowing & CLI
├── crates/
│   ├── core/         # Ladder AST, IL parser/generator, FX3U/FX1N compiler/decompiler, special_regs (Auto PLC Tags D8xxx/M8xxx), simulator & FX protocol codec
│   └── ui/           # egui 0.37 Ladder canvas, 4 schematic styles, FX serial, Modbus TCP bridge, updater & hardware dialogs
├── example/          # 14 ready-to-run .il ladder example programs
├── docs/             # Protocol specs, FX3U ladder rules & RP2040 .uf2 firmware
├── assets/           # Brand logos, desktop icons & .desktop entry
└── home_page/        # Static product website (GitHub Pages)
```

---

## 🛠️ การคอมไพล์และทดสอบจากซอร์สโค้ด (Build & Test from Source)

ต้องติดตั้ง [Rust Toolchain](https://rustup.rs/) (Rust 2021 edition ขึ้นไป):

```bash
# รันโปรแกรม Desktop IDE
cargo run --release -p fxladder-studio

# รันชุดทดสอบทั้งหมดใน Workspace
cargo test --workspace
```

---

## 📦 ดาวน์โหลด & สัญญาอนุญาต (Releases & License)

- **ดาวน์โหลดเวอร์ชันพร้อมใช้งาน (Pre-built Binaries)**: [GitHub Releases](https://github.com/pksofttech/FXLadder_Stdio/releases)
- **เว็บไซต์อย่างเป็นทางการ (Official Website)**: [https://pksofttech.github.io/FXLadder_Stdio/](https://pksofttech.github.io/FXLadder_Stdio/)
- **สัญญาอนุญาต (License)**: เผยแพร่ภายใต้สัญญาอนุญาตคู่ **`MIT OR Apache-2.0`**

---

## 💖 ร่วมสนับสนุนการพัฒนา (Support & Donate)

หาก **FXLadder Studio** ช่วยให้งานออกแบบวงจร PLC การเรียนรู้ หรือการทดสอบร่วมกับ PKS Factory Simulator / Factory I/O ของคุณสะดวกและรวดเร็วขึ้น สามารถร่วมสนับสนุนการพัฒนาต่อยอดได้ที่:

- ☕ **Buy Me a Coffee**: [https://buymeacoffee.com/pksofttech](https://buymeacoffee.com/pksofttech)
- ❤️ **GitHub Sponsors**: [https://github.com/sponsors/pksofttech](https://github.com/sponsors/pksofttech)
- 🇹🇭 **PromptPay (QR Code)**: [https://pksofttech.github.io/FXLadder_Stdio/#donate](https://pksofttech.github.io/FXLadder_Stdio/#donate)
