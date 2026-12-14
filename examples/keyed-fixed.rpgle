     FBINS      U    E           K DISK
     DZONE             S              1A   INZ('A')
     DSLOT             S              3P 0 INZ(2)
     C     LOOK          KLIST
     C                   KFLD                    ZONE
     C                   KFLD                    SLOT
     C     LOOK          SETLL     BINS                                   33
     C     *IN33         DSPLY
     C     ZONE          READE     BINS
     C                   ADD       1             QTY
     C                   UPDATE    BINREC
     C     LOOK          CHAIN(N)  BINS
     C     QTY           DSPLY
     C     ZONE          SETGT     BINS
     C                   READP     BINS
     C     QTY           DSPLY
