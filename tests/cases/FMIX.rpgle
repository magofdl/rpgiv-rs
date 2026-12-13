     D TOTAL           S             10 0  INZ(0)
     D IDX             S             10 0  INZ(0)
     C                   EVAL      TOTAL = 3
      /free
       total = total + 50;
      /end-free
     C                   EVAL      TOTAL = TOTAL + 2
     C                   EVAL      *INLR = *ON
     C                   RETURN
