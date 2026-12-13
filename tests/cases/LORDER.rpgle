**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
DOW IDX < 3;
IDX = IDX + 1;
TOTAL = TOTAL * 10 + IDX;
TOTAL = TOTAL * 10 + 9;
ENDDO;
*inlr = *on;
return;
