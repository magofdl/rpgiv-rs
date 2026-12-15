**free
dcl-f bins keyed usage(*update);
chain ('A':2) bins;
if %found(bins);
  qty += 1;
  update binrec;
endif;
*inlr = *on;
