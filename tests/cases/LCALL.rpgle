**free
dcl-s total packed(10:0) inz(0);
dcl-s idx packed(10:0) inz(0);
dcl-s ptr pointer(*proc);
dcl-pr calc packed(10:0) extproc(ptr);
end-pr;
ptr = %paddr(localCalc);
total = calc();
*inlr = *on;
return;
dcl-proc localCalc;
dcl-pi *n packed(10:0);
end-pi;
return 55;
end-proc;
