**free
dcl-f bins keyed usage(*update);
dcl-f panel workstn;
read bins;
dow not %eof(bins);
  exfmt edit;
  if *in03;
    leave;
  endif;
  update binrec;
  read bins;
enddo;
*inlr = *on;
