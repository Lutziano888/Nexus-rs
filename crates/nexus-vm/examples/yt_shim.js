var document = { documentElement: {}, createElement: function () { return { style: {}, setAttribute: function(){}, appendChild: function(){} }; }, addEventListener: function(){}, readyState: 'loading', cookie: '', location: {href: 'https://www.youtube.com/'} };
var navigator = { userAgent: 'Mozilla/5.0', language: 'en', languages: ['en'], platform: 'x' };
var location = { href: 'https://www.youtube.com/', hostname: 'www.youtube.com', protocol: 'https:', search: '', hash: '', pathname: '/', origin: 'https://www.youtube.com' };
window.document = document; window.navigator = navigator; window.location = location;
function MessageChannel() { this.port1 = { postMessage: function(){}, onmessage: null, close: function(){} }; this.port2 = { postMessage: function(){}, onmessage: null, close: function(){} }; }
function CustomEvent(){}
function stubEl(d) { return { content: d ? null : stubEl(1), style: {}, dataset: {}, children: [], childNodes: [], classList: { add: function(){}, remove: function(){}, contains: function(){ return false; }, toggle: function(){} }, setAttribute: function(){}, getAttribute: function(){ return null; }, hasAttribute: function(){ return false; }, removeAttribute: function(){}, appendChild: function(x){ return x; }, addEventListener: function(){}, removeEventListener: function(){}, querySelector: function(){ return null; }, querySelectorAll: function(){ return []; }, getElementsByTagName: function(){ return []; }, insertBefore: function(x){ return x; }, removeChild: function(x){ return x; }, cloneNode: function(){ return stubEl(); }, contains: function(){ return false; }, dispatchEvent: function(){ return true; }, getBoundingClientRect: function(){ return {left:0,top:0,width:0,height:0,right:0,bottom:0}; } }; }
['getElementById','createElement','createElementNS','createTextNode','createComment','createDocumentFragment','querySelector'].forEach(function (m) { document[m] = function () { return stubEl(); }; });
document.querySelectorAll = document.getElementsByTagName = document.getElementsByClassName = function () { return []; };
document.body = stubEl(); document.head = stubEl(); document.documentElement = stubEl(); document.dispatchEvent = function(){ return true; }; document.removeEventListener = function(){};
window.addEventListener = window.removeEventListener = window.dispatchEvent = function(){};
window.matchMedia = function () { return { matches: false, addListener: function(){}, addEventListener: function(){} }; };
window.getComputedStyle = function () { return {}; };
window.innerWidth = 1920; window.innerHeight = 1080; window.devicePixelRatio = 1;
var localStorage = { getItem: function(){ return null; }, setItem: function(){}, removeItem: function(){} }; var sessionStorage = localStorage;
var XMLHttpRequest = function () {}; var fetch = function () { return new Promise(function(){}); };
var screen = {width:1920,height:1080}; var history = { pushState: function(){}, replaceState: function(){} };
var Event = function (t) { this.type = t; };
function HTMLElement(){}
function Element(){}
var customElements = { define: function(){}, get: function(){ return function(){}; }, whenDefined: function(){ return Promise.resolve(); }, polyfillWrapFlushCallback: function(){} }; window.customElements = customElements;
window.HTMLElement = HTMLElement; window.Element = Element;
function Document(){}
function MutationObserver(){} window.MutationObserver=MutationObserver;
['observe','unobserve','disconnect','takeRecords'].forEach(function (m) { MutationObserver.prototype[m] = function () { return []; }; });
function HTMLTemplateElement(){} window.HTMLTemplateElement=HTMLTemplateElement; ['observe','unobserve','disconnect','takeRecords'].forEach(function (m) { HTMLTemplateElement.prototype[m] = function () { return []; }; });
function Node(){} window.Node=Node; ['observe','unobserve','disconnect','takeRecords'].forEach(function (m) { Node.prototype[m] = function () { return []; }; });
function DocumentFragment(){} window.DocumentFragment=DocumentFragment; ['observe','unobserve','disconnect','takeRecords'].forEach(function (m) { DocumentFragment.prototype[m] = function () { return []; }; });
function ShadowRoot(){} window.ShadowRoot=ShadowRoot; ['observe','unobserve','disconnect','takeRecords'].forEach(function (m) { ShadowRoot.prototype[m] = function () { return []; }; });
function HTMLImageElement(){} window.HTMLImageElement=HTMLImageElement; ['observe','unobserve','disconnect','takeRecords'].forEach(function (m) { HTMLImageElement.prototype[m] = function () { return []; }; });
function $M(){} window.$M=$M; ['observe','unobserve','disconnect','takeRecords'].forEach(function (m) { $M.prototype[m] = function () { return []; }; });
function HTMLDivElement(){} window.HTMLDivElement=HTMLDivElement;
function KeyboardEvent(){} window.KeyboardEvent=KeyboardEvent;
function MouseEvent(){} window.MouseEvent=MouseEvent;
function Range(){} window.Range=Range;
function HTMLFormElement(){} window.HTMLFormElement=HTMLFormElement;
function HTMLTextAreaElement(){} window.HTMLTextAreaElement=HTMLTextAreaElement;
function HTMLInputElement(){} window.HTMLInputElement=HTMLInputElement;
function HTMLVideoElement(){} window.HTMLVideoElement=HTMLVideoElement;
function FocusEvent(){} window.FocusEvent=FocusEvent;
