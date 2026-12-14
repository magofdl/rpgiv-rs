**free
ctl-opt main(start);
/copy LAB/SRC,API
dcl-proc start;
  dcl-pi *n;
  end-pi;
  dcl-ds data likeds(packet);
  dcl-s target pointer(*proc);
  dcl-pr indirect int(10) extproc(target);
    p likeds(packet) const;
  end-pr;
  data.first.n=6;
  callp bump(data);
  dsply valid(data);
  dsply amount(data);
  target=%paddr(amount);
  dsply indirect(data);
  dsply data.first.n;
end-proc;
