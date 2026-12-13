**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
dcl-ds row qualified;
amount packed(10:0);
end-ds;
row.amount = 55;
total = row.amount;
*inlr = *on;
return;
