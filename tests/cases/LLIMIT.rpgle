**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
DOW IDX < 2501;
IDX = IDX + 1;
TOTAL = TOTAL + 1;
IF TOTAL = 2500;
LEAVE;
ENDIF;
ENDDO;
*inlr = *on;
return;
