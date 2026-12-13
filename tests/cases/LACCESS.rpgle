**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
IDX = 7;
IF IDX = 8 OR IDX = 9999;
TOTAL = 1;
ELSE;
TOTAL = 77;
ENDIF;
*inlr = *on;
return;
