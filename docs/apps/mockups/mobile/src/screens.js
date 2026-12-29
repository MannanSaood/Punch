const SCREENS=[
 ['Start',[['home','Home'],['home-empty','First start'],['home-active','Something running'],['home-offline','Offline']]],
 ['Send',[['pick','Choose files'],['share','Shared from another app'],['checking','Checking the file'],['code','Code'],['data','Mobile data warning']]],
 ['Receive',[['enter','Enter a code'],['enter-wrong','Wrong code'],['enter-none','Nobody waiting'],['opening','Checking the code'],['accept','Accept: no known risk'],['accept-risk','Accept: high risk'],['accept-many','Accept: several files'],['exists','Name already exists']]],
 ['Transfer',[['trying','Trying a direct connection'],['progress','Direct'],['progress-relay','Through a relay'],['nodirect','Direct only: refused'],['progress-lost','Connection lost'],['done','Done']]],
 ['Devices',[['devices','Devices'],['devices-empty','No devices'],['device','One device'],['pair','Pair: enter code'],['words','Pair: compare words'],['perms','Pair: permissions'],['approval','Needs approval'],['remove','Remove device']]],
 ['Terminal',[['unlock','Unlock'],['shell-wait','Waiting for approval'],['shell','Terminal'],['shell-ended','Stopped by the computer']]],
 ['Ports and chat',[['ports','Ports'],['port-offer','Accept a port'],['port-open','Port open'],['chat','Chat'],['chat-left','Chat: other side left']]],
 ['History and settings',[['history','History'],['history-empty','No history'],['settings','Settings'],['doctor','Network check'],['lan','Local network permission'],['notification','Notification']]],
];
const LABEL=Object.fromEntries(SCREENS.flatMap(g=>g[1]));
