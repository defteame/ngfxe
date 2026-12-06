<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-pmic-uem

The UEM, the DCT-4 phones' power and audio companion chip, by its register maps (UEMK_EDGE and UEMEK): interrupts, the
RTC, the power key and sequence, the watchdog, the charger, the ADC, the SIM supply and the audio outputs. Layer
`models-part`, `no_std`; the UPP and TIKU nodes put it behind CBUS device 1 (a UEMEK also at device 2).

- `Uem`: the model, reached through `Uem::cbus_read` and `Uem::cbus_write`, with its ticks, resets, power sequence and
  the inputs at its pins (the power key, the charger, the SIM detect line, the headset). Its RTC starts from the
  configuration, never the host's clock.
- `Backend`: the register model for a register map; UEMK_EDGE also serves UEMK 4.4.
- `UemPorts`: what the UEM calls in the models around it, implemented once by the node
  ([ports](../../../../../docs/architecture/machine.md#ports)).
- `Transfer`: what a CBUS master hands the UEM when a transfer completes.
- `Lights`, `Vibra`, `Buzzer`: the outputs, decoded from the registers.
- `uemek::Uemek`: the UEMEK's second CBUS device and further ADC inputs.
- `dbus::Dbus`: the DBUS target the DSP reaches in LLE mode.

| Section | Version | Bytes | Holds |
|---|---|---|---|
| `upp.uem` (leaf `uem`) | 2 | 745 | the UEM, the same for every part |
| `upp.uem.uemek` | 1 | | the UEMEK's second device and inputs |
| `upp.uem.dbus` (LLE mode) | 1 | | the DBUS target's registers |

A few of the ADC's channels are read in [TriX](https://github.com/g3gg0/TriX)'s hardware models (g3gg0 and others, with
no licence), for the facts only [R].
