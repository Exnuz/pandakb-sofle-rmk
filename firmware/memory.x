MEMORY
{
  /* Preserve the MBR, stats journal at 0xDC000, storage partition, and Adafruit bootloader. */
  FLASH : ORIGIN = 0x00001000, LENGTH = 876K
  RAM : ORIGIN = 0x20000008, LENGTH = 255K
}
