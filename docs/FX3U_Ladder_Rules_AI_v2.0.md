---
title: "Mitsubishi PLC FX3U-40MT Ladder Diagram — Drawing & Validation Rules for AI"
document_id: "FX3U-LD-AI-RULES"
version: "2.0.0"
language: "th"
status: "project-specification"
rule_profile: "STRICT_EDITOR"
target_platform: "Mitsubishi PLC FX3U-40MT (USB-CDC 38400 7E1 / uPLC Studio)"
---

# Mitsubishi PLC FX3U-40MT — กฎการวาดและตรวจสอบ Ladder Diagram สำหรับ AI

เอกสารนี้เป็นข้อกำหนดอ้างอิงอย่างเป็นทางการ (Project Specification) สำหรับ AI Agent, Ladder Editor, Validator และ Compiler ใน **uPLC Studio** เป้าหมายคือให้การสร้าง ตรวจสอบ คอมไพล์ และดาวน์โหลด Ladder Diagram ลงสู่ **Mitsubishi PLC FX3U-40MT** มีความถูกต้องเชิงโครงสร้าง ตรงตามมาตรฐานเลขฐานแปด (Octal I/O) และปลอดภัยต่อฮาร์ดแวร์ PLC จริง

---

## 1. บทบาทและลำดับความสำคัญของคำสั่งสำหรับ AI

เมื่อ AI สร้าง ตรวจสอบ หรือแก้ไข Ladder Diagram ใน uPLC Studio ให้ยึดลำดับความสำคัญดังนี้:
1. **ความปลอดภัยของฮาร์ดแวร์และโหมด PLC** — ห้ามเขียนลง Physical Input (`X0–X27`) หรือ Special Relay แบบอ่านอย่างเดียว (`M8000`, `M8012`, `M8013`) และต้องตรวจสถานะ `STOP` ก่อนดาวน์โหลดทุกครั้ง
2. **ความถูกต้องของกราฟ Ladder (Graph Topology)** — ปฏิบัติตามกฎ `R01–R25`, `R30`, `R34`, `R37–R42` โดยเคร่งครัด
3. **ความถูกต้องของ Device Address และ Instruction Set ของ FX3U-40MT** — ปฏิบัติตามกฎ `R26–R36` โดยเฉพาะเลขฐานแปด `X0–X27` / `Y0–Y17` และการเข้ารหัส 16-bit FX3U Machine Code
4. **ความสะอาดของโค้ดและคำแนะนำ Lint (`L01–L11`)** — แจ้งเตือนจุดเสี่ยงโดยไม่บล็อกคอมไพล์หากไม่ใช่ `ERROR`

### 1.1 ค่าตั้งต้นของโปรเจกต์ (`ladder_editor_policy`)

```yaml
ladder_editor_policy:
  profile: STRICT_EDITOR
  vendor: Mitsubishi_FX3U
  model: FX3U-40MT
  io_addressing: OCTAL_XY
  inputs: "X0-X27 (24 octal)"
  outputs: "Y0-Y17 (16 octal)"
  auxiliary_relays: "M0-M511"
  special_relays: "M8000-M8255"
  timers: "T0-T255 (100ms timebase, K0..K32767)"
  counters: "C0-C199 (16-bit up counter, K1..K32767)"
  data_registers: "D0-D511, D8000-D8255"
  program_memory:
    start_address: "0x805C"
    max_bytes: 4000
    end_instruction: "0F 00"
  serial_transport: "USB-CDC 38400 7E1 (preserve DTR)"
  require_stop_before_download: true
  verify_readback_after_write: true
  allow_series_coils: false
  allow_contact_after_coil: false
  allow_parallel_output_coils: true
  allow_open_branch: false
  require_left_and_right_rails: true
  allow_reverse_power_flow: false
```

---

## 2. Rule Catalog (กฎหลัก R01–R42)

| Rule ID | Severity | หมวด | คำอธิบายกฎ |
| :--- | :--- | :--- | :--- |
| **R01** | `ERROR` | Rail & Flow | Rung ต้องมี Left Power Rail และ Right Power Rail ครบถ้วน |
| **R02** | `ERROR` | Rail & Flow | ทิศทางการไหลของพลังงาน (Power Flow) ต้องไหลจากซ้ายไปขวาเท่านั้น ห้ามย้อนกลับ |
| **R03** | `ERROR` | Rail & Flow | ห้ามสร้างวงจรปิด/ลูปย้อนกลับ (Cycle / Feedback Wire Loop) ในกราฟของ Rung |
| **R04** | `ERROR` | Structure | Rung ที่ไม่ใช่ Comment-only ต้องมี Output/Instruction อย่างน้อย 1 ตัว |
| **R05** | `ERROR` | Structure | ห้ามต่อสายตรงจาก Left Rail ไปยัง Right Rail โดยไม่มี Element คั่น (Short Circuit) |
| **R06** | `ERROR` | Contact | Contact (`LD`, `LDI`, `AND`, `ANI`, `OR`, `ORI`) ต้องอยู่ในโซนเงื่อนไข (ด้านซ้ายของ Output) |
| **R07** | `ERROR` | Coil | Coil (`OUT`, `SET`, `RST`) ต้องอยู่ฝั่ง Output และต่อถึง Right Rail |
| **R08** | `ERROR` | Coil | **ห้ามต่อ Coil แบบอนุกรม** (`--( Y0 )--( Y1 )--`) ใน `STRICT_EDITOR` |
| **R09** | `ERROR` | Coil | **ห้ามวาง Contact หลัง Coil** (`--( Y0 )--[ X1 ]--`) |
| **R10** | `ERROR` | Branch | ห้ามแตกแขนง (Branch Split) จากด้านหลังของ Coil เพื่อไปขับ Coil หรือ Contact อื่น |
| **R11** | `ERROR` | Branch | ห้ามมีแขนงปลายเปิด (Dangling / Open Branch) ที่ไม่ได้ต่อเข้ากับจุดรวมหรือ Right Rail |
| **R12** | `ERROR` | Branch | ทุก Element บน Rung ต้องเข้าถึงได้จาก Left Rail และมีเส้นทางไปถึง Right Rail |
| **R13** | `ERROR` | Branch | ห้ามมีแขนงว่างเปล่า (Empty Branch) ที่ไม่มี Element ใดอยู่ภายใน |
| **R14** | `ERROR` | Branch | การซ้อนแขนง (Nested Branch) ต้องปิดครบทุกคู่ Split/Merge อย่างสมดุล (`MPS`/`MRD`/`MPP`, `ORB`/`ANB`) |
| **R15** | `WARNING` | Coil | แจ้งเตือนเมื่อมีการใช้ Normal Coil (`OUT`) เขียนลง Internal Relay (`M<n>`) ตัวเดียวกันซ้ำหลาย Rung (Double Coil) |
| **R16** | `ERROR` | Address | Contact/Coil ต้องระบุ Tag หรือ Bit Address ที่ถูกต้อง (เช่น `X0`, `Y0`, `M0`, `M8013`, `T0`, `C0`) ห้ามว่างและห้ามใช้ Word Register (`D0`) แทนบิตโดยไม่มีบิตอินเด็กซ์ |
| **R17** | `ERROR` | Block | Timer (`T<n>`), Counter (`C<n>`), Compare, Math, Move, JMP/LBL ต้องระบุ Operand/Target/Preset ครบถ้วนและค่า Preset ต้องไม่ติดลบ |
| **R18** | `WARNING` | Coil | แจ้งเตือนเมื่อผสม `OUT` กับ `SET`/`RST` บนบิตเดียวกัน หรือมี `SET` โดยไม่มี `RST` |
| **R19** | `ERROR` | Graph | ห้ามมี Node ลอย (Orphan Node) ที่ไม่เชื่อมต่อกับสายไฟใดใน Rung |
| **R20** | `ERROR` | Graph | ลำดับคอลัมน์ใน Rung ต้องสอดคล้องกับลำดับการประเมินจากซ้ายไปขวา |
| **R21** | `ERROR` | Coil | **Coil ต้องเป็น Terminal Output เท่านั้น** ห้ามวาง Coil ไว้ก่อนจุดรวมแขนง (Merge) ที่มี Logic หรือ Coil อื่นต่อท้าย |
| **R22** | `ERROR` | Wiring | ห้ามมีสายซ้อนทับหรือเชื่อมต่อผิดพอร์ต (Input-to-Input / Output-to-Output) |
| **R23** | `ERROR` | Branch | Parallel Output Coils ต้องแตกแขนงจากจุดก่อน Coil และทุกแขนงจบที่ Right Rail |
| **R24** | `ERROR` | Branch | ห้ามวาง Parallel Contact Branch ต่อท้ายหลังโซน Coil |
| **R25** | `ERROR` | Wiring | การเชื่อมข้าม Rung โดยตรงด้วยสายไฟทำไม่ได้ ต้องสื่อสารผ่าน Device (`M<n>`, `T<n>`, `C<n>`, `D<n>`) |
| **R26** | `ERROR` | Write Guard | **ห้ามใช้ `OUT`/`SET`/`RST` เขียนลง Physical Input (`X0–X27`) และ Read-Only Special Relay (`M8000`, `M8012`, `M8013`)** |
| **R27** | `ERROR` | FX3U Octal I/O | **ตรวจสอบช่วงและเลขฐานแปด FX3U-40MT**: `X0–X7, X10–X17, X20–X27` (24 จุด) และ `Y0–Y7, Y10–Y17` (16 จุด) ต้องไม่มีหลัก `8` หรือ `9` และห้ามเกินช่วง; Device อื่นต้องอยู่ในช่วง `M0–M511`, `M8000–M8255`, `T0–T255`, `C0–C199`, `D0–D511`, `D8000–D8255` |
| **R28** | `ERROR` | Type | ชนิดข้อมูลของ Operand ต้องตรงกับคำสั่ง (Bit vs 16-bit Word `D<n>`/`K<val>`) |
| **R29** | `ERROR` | Coil | **ห้ามเขียนซ้ำลง Physical Output (`Y0–Y17`)** ด้วย Normal Coil มากกว่า 1 จุดในทั้งโปรแกรม (Double Physical Output) |
| **R30** | `ERROR` | Execution | ลำดับการสแกนเป็นแบบ Top-to-Bottom, Left-to-Right ตามวงรอบสแกน PLC และจบโปรแกรมด้วยคำสั่ง `END` |
| **R31** | `ERROR` | Symbol | ห้ามใช้ Reserved Keyword เป็นชื่อ Tag และสัญลักษณ์ที่ไม่ใช่ Direct FX3U Address ต้องประกาศใน Global Symbol Table |
| **R32** | `ERROR` | Timer/Counter | Timer ใช้รูปแบบ `OUT T<0..255> K<0..32767>` (ฐานเวลา 100 ms), Counter ใช้ `OUT C<0..199> K<1..32767>` และต้องรีเซ็ตด้วย `RST T<n>` / `RST C<n>` ตามความเหมาะสม |
| **R33** | `WARNING` | Edge/Latch | ควรตรวจสอบการใช้ Edge Trigger (`LDP`/`LDF` หรือ Pulse) และ Latch (`SET`/`RST`) ให้ปลอดภัยเมื่อรีสตาร์ตหรือสลับโหมด RUN/STOP |
| **R34** | `ERROR` | Integrity | ทุก Element ID ในโปรแกรมต้องไม่ซ้ำกัน (Unique Element ID) |
| **R35** | `ERROR` | Jump/Label | คำสั่ง `JMP` ต้องอ้างถึง `LBL` ที่มีอยู่จริง และหลีกเลี่ยง Backward Jump ที่ทำให้ Watchdog Timeout |
| **R36** | `ERROR` | FX3U Bytecode | โปรแกรมต้องคอมไพล์เป็น **16-bit FX3U Machine Code** ที่ตำแหน่ง `0x805C` ขนาดไม่เกิน **4,000 ไบต์**, ปิดท้ายด้วย `END` (`0F 00`), สามารถ Compile ↔ Decompile กลับเป็น Ladder ได้ครบ (Round-Trip) และต้องผ่านการตรวจสอบ Readback (`E01`) หลังเขียน (`E11 + E8760E + B`) |
| **R37** | `ERROR` | Integrity | Rung ID ต้องเรียงลำดับถูกต้องและไม่ซ้ำกัน |
| **R38** | `ERROR` | Integrity | โครงสร้าง JSON/IL ของโปรเจกต์ต้องสมบูรณ์และไม่มี Reference ขาด |
| **R39** | `ERROR` | Integrity | ห้ามแก้ไขหรือลบ Rung ที่อยู่ระหว่างการล็อก/โหมดอ่านอย่างเดียวโดยไม่ได้รับอนุญาต |
| **R40** | `ERROR` | Deploy Gate | **ก่อนดาวน์โหลดโปรแกรมลง FX3U-40MT** ต้องอ่านสถานะ PLC (`E0001C001`) ก่อนเสมอ หากไม่อยู่ในโหมด `STOP` ต้องแจ้งเตือนและขอการยืนยันผู้ใช้เพื่อส่งคำสั่ง `STOP` (`E7250E`) → ตรวจยืนยัน `STOP` → เขียนโปรแกรม → ตรวจ Readback (`E01`) → จึงค่อย `RUN` (`E8250E + E7240E`) |
| **R41** | `WARNING` | Resource | แจ้งเตือนเมื่อจำนวนสเต็ป/ขนาดโปรแกรมเข้าใกล้ขีดจำกัดหน่วยความจำ 4,000 ไบต์ ของ FX3U-40MT |
| **R42** | `INFO` | Audit | รายงานสรุปการตรวจสอบต้องระบุ Rule ID, Severity, Rung Index, Element IDs และคำแนะนำการแก้ไขอย่างครบถ้วน |

---

### R21 — Coil ต้องเป็น Terminal Output ห้าม Coil อยู่ก่อนจุดรวมแขนงที่มี Logic ต่อท้าย

ใน `STRICT_EDITOR` ทุก Coil (`OUT`, `SET`, `RST`) ต้องเป็นจุดสิ้นสุดของเส้นทางพลังงาน (Terminal Output) ที่ต่อเข้ากับ Right Power Rail โดยตรง:
- **อนุญาต**: แตกแขนงจากด้านซ้ายเพื่อขับหลาย Coil ขนานกัน (Parallel Output Coils — `MPS`/`MRD`/`MPP`) โดยทุก Coil จบที่ Right Rail
- **ห้าม**: วาง Coil ในแขนงย่อยแล้วรวมสายกลับเข้าไปขับ Contact หรือ Coil ตัวอื่นต่อด้านขวา

---

## 2.2 รายละเอียดบังคับของ Validator รุ่น 2.0 (R22–R42)

### 2.2.1 Wiring & Branch — R22–R25
- **R22**: จุดต่อทุกเส้นต้องเชื่อมจากพอร์ต Output ด้านซ้ายไปยังพอร์ต Input ด้านขวาเท่านั้น
- **R23**: Parallel Output Coils ต้องมีจุด Split อยู่ก่อนหน้า Coil ตัวแรก และแต่ละแขนงจบที่ Right Rail โดยไม่ Merge กลับมารวมกันเพื่อต่อ Logic
- **R24**: โซนเงื่อนไข (Contact/Compare/Parallel Branch) ต้องจบก่อนเข้าสู่โซน Output
- **R25**: ห้ามลากเส้นข้าม Rung หากต้องการส่งสถานะข้าม Rung ให้ใช้ Auxiliary Relay `M0–M511`, Timer `T0–T255`, Counter `C0–C199` หรือ Data Register `D0–D511`

### 2.2.2 Variables, FB & Writes — R26–R33
- **R26 (Read-Only Guard)**:
  - Physical Inputs `X0–X27` อ่านได้อย่างเดียว (`LD`/`LDI`/`AND`/`ANI`/`OR`/`ORI`) ห้ามสั่ง `OUT`, `SET`, `RST`
  - Special Relays แบบอ่านอย่างเดียว เช่น `M8000` (RUN Monitor Always ON), `M8012` (100 ms Clock), `M8013` (1 s Clock) ห้ามเขียนทับด้วย Coil
- **R27 (FX3U-40MT Octal I/O & Device Range)**:
  - **Inputs (24 จุด ฐานแปด)**: `X0–X7`, `X10–X17`, `X20–X27` (ห้ามใช้เลขที่มีหลัก `8` หรือ `9` เช่น `X8`, `X9`, `X18`, `X19` และห้ามเกิน `X27` เช่น `X30`)
  - **Outputs (16 จุด ฐานแปด)**: `Y0–Y7`, `Y10–Y17` (ห้ามใช้เลขที่มีหลัก `8` หรือ `9` เช่น `Y8`, `Y9` และห้ามเกิน `Y17` เช่น `Y20`)
  - **Auxiliary Relays**: `M0–M511`
  - **Special Relays**: `M8000–M8255`
  - **Timers**: `T0–T255`
  - **Counters**: `C0–C199`
  - **Data Registers**: `D0–D511`, `D8000–D8255`
- **R28–R29**: แยกชนิดบิตและเวิร์ดให้ชัดเจน และห้ามขับ Physical Output `Y0–Y17` ตัวเดียวกันด้วย Normal Coil มากกว่า 1 จุด
- **R31**: ห้ามใช้ Reserved Keyword และต้องประกาศ Symbolic Tag ใน Global Symbol Table หากไม่ได้ใช้ Direct FX3U Address
- **R32 (FX3U Timers & Counters)**:
  - Timer: `OUT T<n> K<val>` โดยฐานเวลาเป็น **100 ms/tick** (`K10` = 1.0 วินาที, `K0..K32767`)
  - Counter: `OUT C<n> K<val>` ช่วงค่า Preset `K1..K32767` และรีเซ็ตด้วย `RST C<n>` (หรือ `RST T<n>` สำหรับ Timer)

### 2.2.3 Editor Integrity & Execution — R30, R34–R42
- **R30**: การประมวลผลไล่จาก Rung 0 ลงล่างสุด และปิดท้ายด้วยคำสั่ง `END` (`0F 00`)
- **R34, R37, R38, R39**: โครงสร้าง ID ของ Rung และ Element ต้องไม่ซ้ำและ serialize/deserialize ได้สมบูรณ์
- **R36 (FX3U 16-bit Machine Code & Readback Verification)**:
  - คอมไพล์เป็น 16-bit FX3U Machine Code เริ่มที่ `0x805C`, ขนาดสูงสุด `4,000` ไบต์, ปิดท้าย `0F 00` (`END`)
  - รองรับการคอมไพล์และดีคอมไพล์กลับไปมา (Round-Trip: Ladder → FX3U Machine Code → Ladder)
  - หลังส่งเฟรมเขียนโปรแกรม (`E11` + `E8760E` + `B`) ต้องอ่านกลับด้วยคำสั่ง `E01` เพื่อยืนยันความถูกต้องแบบ Byte-for-Byte
- **R40 (STOP-Before-Download Safety Gate)**:
  - ก่อนเขียนโปรแกรมลง PLC ทุกครั้ง ต้องส่ง `E0001C001` เพื่อตรวจสถานะ PLC
  - หาก PLC ไม่อยู่ในโหมด `STOP` ต้องหยุดขั้นตอนและแสดงกล่องยืนยันให้ผู้ใช้ตัดสินใจ
  - เมื่อผู้ใช้ยืนยัน ให้ส่ง `E7250E` เพื่อสั่ง `STOP` → ตรวจซ้ำด้วย `E0001C001` จนยืนยันว่าเป็น `STOP` → เขียนโปรแกรม + ตรวจ Readback (`E01`) → จึงสั่ง `RUN` (`E8250E` + `E7240E`)

### 2.2.4 Source of Truth สำหรับ AI
แหล่งข้อมูลอ้างอิงหลักในโค้ดเบสของ uPLC Studio ได้แก่:
1. `crates/core/src/validator.rs` — กฎตรวจสอบ `STRICT_EDITOR` และ `R27` Octal I/O Validator
2. `crates/core/src/fx_compiler.rs` — คอมไพเลอร์และดีคอมไพเลอร์ 16-bit FX3U Machine Code
3. `crates/core/src/fx_protocol.rs` — โปรโตคอล Serial 38400 7E1 สำหรับ FX3U-40MT (`E00`/`E01`/`E11`/`E7250E`/`E8250E`/`E7240E`)
4. `crates/ui/src/app.rs` — กลไก STOP-Before-Download Safety Gate และ Online Monitor
5. `docs/PICO_FX1N_PROTOCOL_RUST.md` — บันทึกโปรโตคอลและแผนที่หน่วยความจำที่ทดสอบกับฮาร์ดแวร์จริง

### 2.2.5 ข้อควรระวังเกี่ยวกับการย้ายจาก v1.3
- เลิกใช้รูปแบบอ้างอิงแบบ IEC `%IX0.0`, `%QX0.0`, `%MX0.0`, `%MW0` ใน UI และเอกสารใหม่ทั้งหมด ให้ใช้รูปแบบ Mitsubishi FX3U (`X0`, `Y0`, `M0`, `D0`, `T0`, `C0`) เป็นหลัก
- เลข `X8`, `X9`, `Y8`, `Y9` ผิดกฎ `R27` ทันทีเนื่องจาก I/O ของ FX3U เป็นระบบฐานแปด (Octal)

---

## 3. ตัวอย่าง Ladder Diagram (ASCII)

### TC01 — Contact ต่ออนุกรม: PASS
```text
|----[ X0 ]----[ X1 ]----( Y0 )----|
```
- **IL / FX3U**: `LD X0`, `AND X1`, `OUT Y0`

### TC02 — Contact ต่อขนาน: PASS
```text
|----+----[ X0 ]----+----( Y0 )----|
     +----[ X1 ]----+
```
- **IL / FX3U**: `LD X0`, `OR X1`, `OUT Y0`

### TC03 — Coil ต่อขนาน: PASS (`STRICT_EDITOR`)
```text
|----[ X0 ]----+----( Y0 )----|
               +----( Y1 )----|
```
- **IL / FX3U**: `LD X0`, `OUT Y0`, `OUT Y1` (หรือใช้ `MPS`/`MPP` เมื่อมีเงื่อนไขย่อยในแต่ละแขนง)

### TC04 — Coil ต่ออนุกรม: FAIL (`R08`)
```text
|----[ X0 ]----( Y0 )----( Y1 )----|
```
- **เหตุผล**: ผิดกฎ `R08` ห้ามวาง Coil ต่ออนุกรมกัน ให้แยกเป็น Parallel Output Coils แทน

### TC05 — Contact หลัง Coil: FAIL (`R09`)
```text
|----[ X0 ]----( Y0 )----[ X1 ]----|
```
- **เหตุผล**: ผิดกฎ `R09` ห้ามมี Contact อยู่ด้านขวาของ Coil

### TC06 — Branch ปลายเปิด: FAIL (`R11`, `R12`)
```text
|----+----[ X0 ]----( Y0 )----|
     +----[ X1 ]
```
- **เหตุผล**: แขนง `[ X1 ]` ไม่ได้ต่อกลับเข้าจุดรวมหรือ Right Rail

### TC07 — Coil ขนานโดยแตกแขนงหลัง Coil: FAIL (`R10`)
```text
|----[ X0 ]----( Y0 )----+----( Y1 )----|
```
- **เหตุผล**: ผิดกฎ `R10` ห้ามแตกแขนงหลังจากผ่าน Coil แล้ว

### TC08 — Contact แบบ NC และ Timer/Counter FX3U: PASS
```text
|----[ X0 ]----[/X2 ]----[ M8013 ]----( M0 )----|
|----[ M0 ]--------------------------( OUT T0 K10 )----|
|----[ T0 ]--------------------------( OUT C0 K3 )----|
|----[ X1 ]--------------------------( RST C0 )----|
```
- **หมายเหตุ**: `M8013` คือพัลส์นาฬิกา 1 วินาที, `OUT T0 K10` หน่วงเวลา 1.0 วินาที (10 × 100 ms), `OUT C0 K3` นับครบ 3 ครั้ง และ `RST C0` รีเซ็ตเคาน์เตอร์

### TC09 — Coil อยู่ในแขนงก่อนจุดรวม แล้วมี Coil อีกตัวหลังจุดรวม: FAIL (`R21`)
```text
|----+----[ X0 ]----( M0 )----+----( Y0 )----|
     +----[ X1 ]--------------+
```
- **เหตุผล**: ผิดกฎ `R21` เพราะ `( M0 )` อยู่ก่อนจุดรวมที่มี `( Y0 )` ต่อท้าย ให้แยกเป็น Parallel Output Branch ที่ถูกต้องแทน

---

## 4. วิธีตรวจสอบเชิงโครงสร้าง (Graph Validation)

1. **Rail Connectivity Check (`R01`, `R11`, `R12`, `R19`)**: สร้าง Directed Graph จาก Left Rail → Element → Right Rail ตรวจว่าทุกโหนดเข้าถึงได้จาก Left Rail (Forward BFS) และมีเส้นทางไปถึง Right Rail (Backward BFS)
2. **Acyclic & Left-to-Right Check (`R02`, `R03`, `R20`)**: ตรวจวงจรวน (Cycle Detection via DFS) และตรวจว่าพิกัดคอลัมน์ของปลายสายต้องไม่ย้อนซ้าย
3. **Zone & Terminal Coil Check (`R06–R10`, `R21`, `R23`, `R24`)**: เมื่อพบ Coil บนเส้นทางใด ห้ามมี Contact หรือ Coil ต่อท้าย และห้าม Merge กลับเข้าสู่เส้นทางที่มี Logic/Output ต่อท้าย
4. **Device & Octal Range Check (`R16`, `R17`, `R26`, `R27`, `R29`, `R31`, `R32`)**:
   - ตรวจ `X<digits>`: ห้ามมีหลัก `8`/`9` และค่าฐานแปดต้อง `<= 0o27` (`23`)
   - ตรวจ `Y<digits>`: ห้ามมีหลัก `8`/`9` และค่าฐานแปดต้อง `<= 0o17` (`15`)
   - ตรวจ Write Protection บน `X0–X27`, `M8000`, `M8012`, `M8013`
   - ตรวจ Double Physical Output (`R29`) บน `Y0–Y17`
5. **Compiler & Deploy Gate Check (`R36`, `R40`)**:
   - คอมไพล์เป็น FX3U 16-bit Machine Code, ตรวจขนาด `<= 4000` ไบต์, ปิดท้าย `0F 00`
   - ตรวจโหมด PLC ผ่าน `E0001C001` ก่อนเขียนทุกครั้ง

---

## 5. Additional Validation / Lint (`L01–L11`)

| Lint ID | Severity | คำอธิบาย |
| :--- | :--- | :--- |
| **L01** | `INFO` | Rung ว่างหรือมีเฉพาะคอมเมนต์ (Comment-only Rung) |
| **L02** | `WARNING` | มี Contact ที่ซ้ำซ้อนกันในแขนงอนุกรมเดียวกัน (เช่น `[ X0 ]--[ X0 ]`) |
| **L03** | `WARNING` | มีเงื่อนไขขัดแย้งกันในแขนงอนุกรมเดียวกัน (เช่น `[ X0 ]--[/X0 ]` ทำให้เป็นเท็จเสมอ) |
| **L04** | `INFO` | แนะนำให้เพิ่มคำอธิบาย Rung Comment หรือ Symbol Description เพื่อให้อ่านง่าย |
| **L05** | `WARNING` | ประกาศ Symbol ไว้ใน Global Symbol Table แต่ไม่ได้ใช้งานในโปรแกรม |
| **L06** | `WARNING` | ใช้ `SET` โดยไม่มี `RST` สำหรับบิตเดียวกันในทั้งโปรแกรม |
| **L07** | `WARNING` | ใช้ `RST` โดยไม่มี `SET` หรือ `OUT` สำหรับบิตเดียวกัน |
| **L08** | `UNKNOWN` | ตัวดำเนินการ (Operator Signature) ของ Compare/Math/Bitwise ไม่อยู่ในชุดมาตรฐาน |
| **L09** | `WARNING` | ความลึกของการซ้อน Branch เกินระดับที่แนะนำสำหรับหน้าจอและ Stack (`MPS`/`MPP`) |
| **L10** | `WARNING` | Timer/Counter มีค่า Preset เป็น `K0` ซึ่งอาจทำงานทันทีโดยไม่หน่วงเวลา |
| **L11** | `INFO` | ขนาดโปรแกรมเกิน 80% ของหน่วยความจำ 4,000 ไบต์ของ FX3U-40MT |

---

## 6. รูปแบบรายงาน Validation ที่ AI ควรส่งกลับ

```json
{
  "schema_version": "2.0.0",
  "rule_profile": "STRICT_EDITOR",
  "target_vendor": "Mitsubishi FX3U-40MT",
  "can_compile": false,
  "summary": {
    "errors": 1,
    "warnings": 0,
    "unknowns": 0,
    "infos": 0
  },
  "issues": [
    {
      "rule_id": "R27",
      "severity": "ERROR",
      "rung_idx": 0,
      "element_ids": [1],
      "message": "Invalid FX3U-40MT octal input address 'X8': out of range or contains non-octal digit (8/9)",
      "suggestion": "Use valid FX3U-40MT octal input addresses: X0–X7, X10–X17, X20–X27 (24 inputs)"
    }
  ]
}
```

---

## 7. Acceptance Tests ที่ต้องผ่านก่อนปล่อย Validator (`TC01–TC42`)

### กลุ่มพื้นฐาน (TC01–TC18)
| Test ID | กรณีทดสอบ | ผลที่คาดหวัง |
| :--- | :--- | :--- |
| **TC01** | `[ X0 ]--[ X1 ]--( Y0 )` | `PASS` |
| **TC02** | `[ X0 ] \|\| [ X1 ] -- ( Y0 )` | `PASS` |
| **TC03** | `[ X0 ] -- ( Y0 ) \|\| ( Y1 )` (Parallel Output Coils) | `PASS` |
| **TC04** | `[ X0 ]--( Y0 )--( Y1 )` (Series Coils) | `FAIL (R08)` |
| **TC05** | `[ X0 ]--( Y0 )--[ X1 ]` (Contact after Coil) | `FAIL (R09)` |
| **TC06** | Branch ปลายเปิดไม่เชื่อมกลับ | `FAIL (R11, R12)` |
| **TC07** | แตกแขนงหลัง Coil ไปยัง Coil อื่น | `FAIL (R10)` |
| **TC08** | `[ X0 ]--[/X2 ]--( Y0 )` (NC Contact) | `PASS` |
| **TC09** | Coil ในแขนงก่อน Merge แล้วมี Coil ต่อหลัง Merge | `FAIL (R21)` |
| **TC10** | ลวดต่อตรงจาก Left Rail ไป Right Rail | `FAIL (R05)` |
| **TC11** | Rung ไม่มี Output | `FAIL (R04)` |
| **TC12** | Empty Branch ไม่มี Element | `FAIL (R13)` |
| **TC13** | Contact/Coil ไม่มีชื่อ Address | `FAIL (R16)` |
| **TC14** | Contact ใช้ Word Register `D0` โดยไม่ระบุบิต | `FAIL (R16)` |
| **TC15** | Double Coil บน Internal Relay `M0` สอง Rung | `WARNING (R15)` |
| **TC16** | ผสม `OUT M0` กับ `SET M0`/`RST M0` | `WARNING (R18)` |
| **TC17** | Timer `T0` มี Preset ติดลบ | `FAIL (R17)` |
| **TC18** | Nested Parallel Branches ซ้อนกันอย่างสมดุล | `PASS` |

### กลุ่ม FX3U-40MT และ Editor Integrity (TC19–TC42)
| Test ID | กรณีทดสอบ | ผลที่คาดหวัง |
| :--- | :--- | :--- |
| **TC19** | เขียน Coil ลง Physical Input `( X0 )` | `FAIL (R26)` |
| **TC20** | เขียน Coil ลง Read-Only Special Relay `( M8000 )` หรือ `( M8013 )` | `FAIL (R26)` |
| **TC21** | ใช้ Input ฐานแปดถูกต้อง: `X0`, `X7`, `X10`, `X27` | `PASS` |
| **TC22** | ใช้ Output ฐานแปดถูกต้อง: `Y0`, `Y7`, `Y10`, `Y17` | `PASS` |
| **TC23** | ใช้ Input เลขฐานสิบผิดกฎฐานแปด: `X8`, `X9` | `FAIL (R27)` |
| **TC24** | ใช้ Input เกินช่วง FX3U-40MT: `X30` | `FAIL (R27)` |
| **TC25** | ใช้ Output เลขฐานสิบผิดกฎฐานแปด: `Y8`, `Y9` | `FAIL (R27)` |
| **TC26** | ใช้ Output เกินช่วง FX3U-40MT: `Y20` | `FAIL (R27)` |
| **TC27** | Double Physical Output บน `Y0` สอง Rung | `FAIL (R29)` |
| **TC28** | ใช้ Reserved Keyword (เช่น `LD`, `AND`, `OUT`) เป็นชื่อ Tag | `FAIL (R31)` |
| **TC29** | ใช้ Symbolic Tag ที่ไม่ได้ประกาศใน Global Symbol Table | `FAIL (R31)` |
| **TC30** | ใช้ Symbolic Tag ที่ประกาศใน Global Symbol Table (เช่น `START_PB -> X0`) | `PASS` |
| **TC31** | ใช้ Timer `OUT T0 K10` (1.0 s) และ Contact `[ T0 ]` | `PASS` |
| **TC32** | ใช้ Counter `OUT C0 K3`, Contact `[ C0 ]` และ `RST C0` | `PASS` |
| **TC33** | ใช้ Special Clock Relay `[ M8013 ]` ขับ `( Y0 )` | `PASS` |
| **TC34** | ซ้ำ Element ID ภายในโปรแกรม | `FAIL (R34)` |
| **TC35** | `JMP` อ้างถึง Label ที่ไม่มีอยู่จริง | `FAIL (R35)` |
| **TC36** | คอมไพล์ Ladder → FX3U 16-bit Machine Code ปิดท้ายด้วย `0F 00` (`END`) | `PASS (R36)` |
| **TC37** | Round-Trip: Ladder → FX3U Machine Code → Decompile กลับเป็น Ladder เดิม | `PASS (R36)` |
| **TC38** | ขนาดโปรแกรมเกิน 4,000 ไบต์ | `FAIL (R36)` |
| **TC39** | ตรวจ Readback (`E01`) หลังเขียนโปรแกรม (`E11 + E8760E + B`) ตรงกันทุกไบต์ | `PASS (R36)` |
| **TC40** | กด Write to PLC ขณะ PLC อยู่ในโหมด `RUN` → ระบบบล็อกและแสดงกล่องยืนยัน STOP | `PASS (R40)` |
| **TC41** | ผู้ใช้ยืนยัน STOP → ส่ง `E7250E` → ยืนยัน `STOP` (`E0001C001`) → เขียน → Readback → `RUN` (`E8250E + E7240E`) | `PASS (R40)` |
| **TC42** | รายงาน Validation JSON มี `rule_id`, `severity`, `rung_idx`, `element_ids`, `message`, `suggestion` ครบ | `PASS (R42)` |

---

## 8. ขอบเขตตามมาตรฐานและข้อกำหนด FX3U-40MT

uPLC Studio เวอร์ชัน 2.0 มุ่งเน้นเฉพาะ **Mitsubishi PLC FX3U-40MT** (24 Octal Inputs `X0–X27`, 16 Octal Transistor Outputs `Y0–Y17`) โดยตัดเป้าเดิม (OpenPLC, RP2040 Micro-VM, STM32F103C6T6) ออกทั้งหมด เพื่อให้ทั้ง Editor, Local Simulator, Validator, Compiler และ Online Monitor สอดคล้องกับฮาร์ดแวร์ FX3U จริง 100%

---

## 9. Supported FX3U Instruction Encoding Table

ตารางคำสั่งพื้นฐาน 16-bit Machine Code ของ Mitsubishi FX3U-40MT ที่รองรับใน `crates/core/src/fx_compiler.rs`:

| Instruction | ความหมาย | กลุ่ม Device ที่รองรับ | หมายเหตุการเข้ารหัส (Little-Endian 16-bit) |
| :--- | :--- | :--- | :--- |
| `LD` | โหลดเงื่อนไข NO เริ่มต้น | `X`, `Y`, `M`, `M8000+`, `T`, `C` | Base opcode + device offset |
| `LDI` | โหลดเงื่อนไข NC เริ่มต้น | `X`, `Y`, `M`, `M8000+`, `T`, `C` | Base opcode + device offset |
| `AND` | เชื่อมอนุกรม NO | `X`, `Y`, `M`, `M8000+`, `T`, `C` | Base opcode + device offset |
| `ANI` | เชื่อมอนุกรม NC | `X`, `Y`, `M`, `M8000+`, `T`, `C` | Base opcode + device offset |
| `OR` | เชื่อมขนาน NO | `X`, `Y`, `M`, `M8000+`, `T`, `C` | Base opcode + device offset |
| `ORI` | เชื่อมขนาน NC | `X`, `Y`, `M`, `M8000+`, `T`, `C` | Base opcode + device offset |
| `ORB` | รวมบล็อกขนาน (OR Block) | — | `F9 FF` |
| `ANB` | รวมบล็อกอนุกรม (AND Block) | — | `F8 FF` |
| `MPS` | Push ผลลัพธ์ลง Stack | — | `FA FF` |
| `MRD` | อ่านค่าบนสุดของ Stack | — | `FB FF` |
| `MPP` | Pop ผลลัพธ์ออกจาก Stack | — | `FC FF` |
| `OUT` | ขับคอยล์เอาต์พุต / Timer / Counter | `Y`, `M`, `M8000+`, `T K<val>`, `C K<val>` | Timer/Counter ตามด้วยค่า `K` 16-bit |
| `SET` | สั่ง Latch ON | `Y`, `M`, `M8000+` | Base opcode + device offset |
| `RST` | สั่ง Reset OFF / เคลียร์ Timer/Counter | `Y`, `M`, `M8000+`, `T`, `C` | Base opcode + device offset |
| `END` | จบโปรแกรมหลัก | — | `0F 00` (ต้องอยู่ท้ายสุดเสมอ) |

---

## 10. FX3U-40MT Hardware Implementation Profile

### 10.1 การเชื่อมต่อ Serial & Transport
- **พอร์ต**: USB-CDC (`/dev/ttyACM*` บน Linux / `COMx` บน Windows)
- **พารามิเตอร์**: `38400 bps`, **7 data bits, Even parity, 1 stop bit (`7E1`)**
- **การจัดการสายสัญญาณ**: ต้องรักษาสถานะ **DTR (Preserve DTR)** ไม่รีเซ็ตบอร์ดโดยไม่จำเป็น และ Pause เธรด Online Monitor แบบ Race-Free ก่อนส่งคำสั่ง Read/Write/RUN/STOP ทุกครั้ง

### 10.2 Hardware-Verified Memory Map & Protocol Commands

| พื้นที่หน่วยความจำ / คำสั่ง | Address / Frame | รายละเอียด |
| :--- | :--- | :--- |
| **Inputs (`X0–X27`)** | `0x0240` | บิตสถานะอินพุต 24 จุด (ฐานแปด) |
| **Outputs (`Y0–Y17`)** | `0x0180` | บิตสถานะเอาต์พุต 16 จุด (ฐานแปด) |
| **Auxiliary Relays (`M0–M511`)** | `0x0100` | บิตสถานะรีเลย์ช่วยภายใน |
| **Special Relays (`M8000–M8255`)** | `0x01C0` | บิตรีเลย์พิเศษระบบ (`M8000`, `M8012`, `M8013` ฯลฯ) |
| **Data Registers (`D0–D511`)** | `0x1000` | รีจิสเตอร์ข้อมูล 16-bit |
| **Program Memory (User Ladder)** | `0x805C` | ขนาดสูงสุด `4,000` ไบต์, ปิดท้ายด้วย `END` (`0F 00`) |
| **Read Status (RUN/STOP)** | `E0001C001` | อ่านสถานะโหมดการทำงานปัจจุบันของ PLC |
| **Read Program / Verify** | `E01` | อ่านโปรแกรมจาก `0x805C` เพื่อ Decompile หรือ Verify Readback |
| **Write Program** | `E11` + `E8760E` + `B` | เขียน Machine Code ลง `0x805C` และ Commit |
| **Request STOP** | `E7250E` | สั่งหยุดการทำงาน PLC ก่อนดาวน์โหลดโปรแกรม |
| **Request RUN** | `E8250E` + `E7240E` | สั่งเริ่มการทำงาน PLC หลังตรวจสอบโปรแกรมผ่านแล้ว |

### 10.3 แหล่งอ้างอิงทางเทคนิค
1. **Mitsubishi Electric FX3S/FX3G/FX3GC/FX3U/FX3UC Series Programming Manual — Basic & Applied Instruction Edition (`JY997D16601`)**
2. **`docs/PICO_FX1N_PROTOCOL_RUST.md`** — เอกสารวิเคราะห์โปรโตคอล 7E1 และแผนที่หน่วยความจำที่ยืนยันผลกับฮาร์ดแวร์จริงในโปรเจกต์ uPLC Studio

---

## 11. คำสั่งย่อสำหรับ AI Agent

> เมื่อสร้างหรือตรวจสอบ Ladder Diagram ใน uPLC Studio ให้ยึดโปรไฟล์ `STRICT_EDITOR` สำหรับ **Mitsubishi PLC FX3U-40MT** เท่านั้น: ใช้เลขฐานแปด `X0–X27` (อินพุตอ่านอย่างเดียว) และ `Y0–Y17` (เอาต์พุตห้าม Double Coil), ปฏิเสธ `X8`/`X9`/`Y8`/`Y9` ด้วย `R27`, ห้ามต่อ Coil อนุกรม (`R08`) หรือวาง Contact หลัง Coil (`R09`) หรือวาง Coil ก่อนจุดรวมที่มี Logic ต่อท้าย (`R21`), ใช้ `OUT T<n> K<val>` (100 ms) และ `OUT C<n> K<val>`/`RST C<n>`, ปิดท้ายโปรแกรมด้วย `END` (`0F 00`) ขนาดไม่เกิน 4,000 ไบต์, และต้องตรวจโหมด `STOP` (`E0001C001`) พร้อมขอการยืนยันก่อนเขียนโปรแกรมและตรวจ Readback (`E01`) ทุกครั้ง

---

## 12. Revision Notes — v2.0.0

- **v2.0.0**: ย้ายข้อกำหนดจาก OpenPLC / IEC 61131-3 (`v1.3.0`) สู่ **Mitsubishi PLC FX3U-40MT** แบบสมบูรณ์
  - เปลี่ยน Policy, ตัวอย่าง ASCII (`TC01–TC09`), JSON Schema และ Acceptance Tests (`TC01–TC42`) เป็นสัญกรณ์ FX3U (`X0–X27`, `Y0–Y17`, `M0–M511`, `M8000–M8255`, `T0–T255`, `C0–C199`, `D0–D511`)
  - เพิ่มการตรวจสอบเลขฐานแปด `R27` (`X0–X7, X10–X17, X20–X27` และ `Y0–Y7, Y10–Y17`) ปฏิเสธหลัก `8`/`9` และค่าเกินช่วง
  - อัปเดต `R26` ป้องกันการเขียนทับ `X0–X27` และ Special Relays แบบอ่านอย่างเดียว (`M8000`, `M8012`, `M8013`)
  - อัปเดต `R32`, `R36`, `R40` ให้ตรงกับ Timer/Counter FX3U, 16-bit Machine Code ที่ `0x805C` (4,000 B, `END = 0F 00`), Readback `E01` และ STOP-Before-Download Safety Gate (`E0001C001` / `E7250E` / `E8250E + E7240E`)
  - เพิ่มตาราง Instruction Encoding และ Hardware-Verified Memory Map สำหรับ FX3U-40MT
