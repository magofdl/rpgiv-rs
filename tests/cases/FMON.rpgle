     D TOTAL           S             10 0  INZ(0)
     D IDX             S             10 0  INZ(0)
     C                   MONITOR
     C                   EVAL      TOTAL = 55
     C                   ON-ERROR
     C                   EVAL      TOTAL = 1
     C                   ENDMON
     C                   EVAL      *INLR = *ON
     C                   RETURN
