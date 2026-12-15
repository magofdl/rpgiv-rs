**free
dcl-f bins keyed usage(*update);
read bins;
dow not %eof(bins);
  if qty < 20;
    qty += 1;
    update binrec;
  endif;
  read bins;
enddo;
*inlr = *on;
