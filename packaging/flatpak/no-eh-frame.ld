/* Crash tables: nothing reads them, a panic ends the program. */
SECTIONS { /DISCARD/ : { *(.eh_frame) *(.eh_frame_hdr) } } INSERT AFTER .text;
