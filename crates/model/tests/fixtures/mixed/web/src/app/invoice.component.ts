import { Component } from '@angular/core';

@Component({ selector: 'app-invoice' })
export class InvoiceComponent {
  title = 'invoice';
  show(): string {
    return this.title;
  }
}
